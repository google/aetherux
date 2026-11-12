// Copyright 2026 Google LLC
//
// Licensed under the Apache License, Version 2.0 (the "License");
// you may not use this file except in compliance with the License.
// You may obtain a copy of the License at
//
//     http://www.apache.org/licenses/LICENSE-2.0
//
// Unless required by applicable law or agreed to in writing, software
// distributed under the License is distributed on an "AS IS" BASIS,
// WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
// See the License for the specific language governing permissions and
// limitations under the License.

import Foundation
import os
import SQLite3  // Apple's native system SQLite library
import aether_client_core_shared  // Import the UniFFI generated core shared module

/// SQLite's `SQLITE_TRANSIENT` destructor is a macro (`(sqlite3_destructor_type)-1`) that is not
/// imported into Swift. Passing it tells SQLite to copy bound text/blob buffers immediately, which
/// is required because the Swift-bridged pointers are only valid for the duration of the call.
private let SQLITE_TRANSIENT = unsafeBitCast(-1, to: sqlite3_destructor_type.self)

/// A failed SQLite call, carrying the result code so corruption can be told apart from an
/// ordinary failure. Converted to the public `NSError` at the API boundary.
private struct SQLiteFailure: Error {
  let code: Int32
  let what: String
}

/// SQLite-backed key/value cache behind the core's `AetherStorageProvider`.
///
/// `@unchecked Sendable`: every access to `db` and the prepared statements is serialised on
/// `queue`, which is what makes handing the provider across isolation domains safe.
///
/// A damaged database file is discarded rather than kept: a file that fails to open or create
/// its schema with `SQLITE_CORRUPT` / `SQLITE_NOTADB`, or an operation that later fails with one
/// of them, causes the file (and its `-wal` / `-shm` / `-journal` side files) to be deleted and
/// recreated empty. The contents are a server-reproducible cache, so losing them costs a refetch;
/// keeping a provider whose every call throws forever would cost the feature. The failing call
/// itself still throws; the next call runs against the fresh database.
public final class StorageProvider: NSObject, AetherStorageProvider, @unchecked Sendable {
  private let databasePath: String
  private var db: OpaquePointer?
  private let queue = DispatchQueue(label: "com.google.aetherux.storage", qos: .userInitiated)
  private let logger = RuntimeEnv.shared.logger

  // Prepared statements, one per query. Each is reset and has its bindings cleared after use.
  private var getStmt: OpaquePointer?
  private var setStmt: OpaquePointer?
  private var removeStmt: OpaquePointer?
  private var clearStmt: OpaquePointer?
  private var purgeStmt: OpaquePointer?

  /// Expired rows are purged on open and once every `purgeInterval` writes.
  private static let purgeInterval = 64
  private var writesSincePurge = 0

  /// How long a call waits on a lock held by another connection (the app extension, a second
  /// provider on the same file) before failing with `SQLITE_BUSY`.
  private static let busyTimeoutMs: Int32 = 1000

  private static let schemaSql =
    "CREATE TABLE IF NOT EXISTS aether_cache (namespace TEXT, key TEXT, value BLOB, "
    + "expires_at INTEGER, PRIMARY KEY (namespace, key));"

  /// Times the database file was discarded and recreated because of corruption. Read on `queue`.
  private var recoveries = 0

  /// Test seam: the next statement preparation fails with this SQLite result code, as if SQLite
  /// had reported it, so the recovery path can be exercised without producing a genuinely corrupt
  /// file mid-session. Read and cleared on `queue`.
  internal var injectedFailureCodeForTesting: Int32?

  public init?(databasePath: String) {
    self.databasePath = databasePath
    super.init()
    let rc: Int32 = queue.sync {
      let first = openLocked()
      guard Self.isCorruption(first) else { return first }
      logger.error(
        "StorageProvider: database is corrupt on open (SQLite \(first, privacy: .public)); recreating it"
      )
      return recreateLocked()
    }
    guard rc == SQLITE_OK else {
      return nil
    }
  }

  deinit {
    // Nothing else can reference the provider any more, so the queue-confined state can be torn
    // down directly.
    closeLocked()
  }

  /// Number of times the database was recreated after corruption. Internal for tests.
  internal var recoveryCount: Int {
    queue.sync { recoveries }
  }

  // MARK: - Connection lifecycle (all on `queue`)

  private static func isCorruption(_ rc: Int32) -> Bool {
    // Mask to the primary result code so extended codes (`SQLITE_CORRUPT_VTAB`, ...) match too.
    let primary = rc & 0xFF
    return primary == SQLITE_CORRUPT || primary == SQLITE_NOTADB
  }

  /// Opens the file, applies the connection settings, creates the schema and purges expired rows.
  /// On any failure the connection is closed again and the SQLite result code is returned.
  private func openLocked() -> Int32 {
    var handle: OpaquePointer?
    let flags = SQLITE_OPEN_READWRITE | SQLITE_OPEN_CREATE | SQLITE_OPEN_FULLMUTEX
    let openRc = sqlite3_open_v2(databasePath, &handle, flags, nil)
    guard openRc == SQLITE_OK, let opened = handle else {
      // Per the SQLite contract a handle may be returned even on failure and must be closed.
      if let handle = handle { sqlite3_close_v2(handle) }
      logger.error(
        "StorageProvider: failed to open database (SQLite \(openRc, privacy: .public))")
      return openRc == SQLITE_OK ? SQLITE_ERROR : openRc
    }
    db = opened
    sqlite3_busy_timeout(opened, Self.busyTimeoutMs)

    // Write-ahead logging is an optimisation for concurrent readers, not a requirement: a volume
    // that refuses it keeps working with the default rollback journal. Corruption surfaces here
    // first, because this is the first statement that reads the file.
    let walRc = sqlite3_exec(opened, "PRAGMA journal_mode=WAL;", nil, nil, nil)
    if Self.isCorruption(walRc) {
      closeLocked()
      return walRc
    }
    if walRc != SQLITE_OK {
      logger.info(
        "StorageProvider: WAL journal unavailable (SQLite \(walRc, privacy: .public)); using the default journal"
      )
    }

    let schemaRc = sqlite3_exec(opened, Self.schemaSql, nil, nil, nil)
    guard schemaRc == SQLITE_OK else {
      logger.error(
        "StorageProvider: failed to create schema (SQLite \(schemaRc, privacy: .public))")
      closeLocked()
      return schemaRc
    }

    Self.applyFileProtection(databasePath: databasePath)
    purgeExpiredLocked()
    return SQLITE_OK
  }

  /// Finalizes every cached statement and closes the connection. Safe to call when already closed.
  private func closeLocked() {
    for slot in [\StorageProvider.getStmt, \.setStmt, \.removeStmt, \.clearStmt, \.purgeStmt] {
      if let stmt = self[keyPath: slot] {
        sqlite3_finalize(stmt)
        self[keyPath: slot] = nil
      }
    }
    if let db = db {
      sqlite3_close_v2(db)
    }
    db = nil
  }

  /// Closes the connection, deletes the database and its side files, and opens a fresh one.
  private func recreateLocked() -> Int32 {
    closeLocked()
    let fm = FileManager.default
    for suffix in ["", "-wal", "-shm", "-journal"] {
      let path = databasePath + suffix
      if fm.fileExists(atPath: path) {
        do {
          try fm.removeItem(atPath: path)
        } catch {
          logger.error(
            "StorageProvider: could not delete \(suffix.isEmpty ? "database" : suffix, privacy: .public) file: \(error.localizedDescription, privacy: .public)"
          )
        }
      }
    }
    recoveries += 1
    return openLocked()
  }

  /// Runs `body` on `queue` against an open connection. A corruption failure discards and
  /// recreates the database so the *next* call works; this call still throws.
  private func perform<T>(_ body: () throws -> T) throws -> T {
    try queue.sync {
      guard db != nil else {
        throw storageError(Int(SQLITE_CANTOPEN), "Storage database is not open")
      }
      do {
        return try body()
      } catch let failure as SQLiteFailure {
        if Self.isCorruption(failure.code) {
          logger.error(
            "StorageProvider: \(failure.what, privacy: .public) hit corruption (SQLite \(failure.code, privacy: .public)); recreating the database"
          )
          let rc = recreateLocked()
          if rc != SQLITE_OK {
            logger.error(
              "StorageProvider: recreating the database failed (SQLite \(rc, privacy: .public)); storage is unavailable"
            )
          }
        }
        throw storageError(Int(failure.code), "\(failure.what) (SQLite \(failure.code))")
      }
    }
  }

  // MARK: - File protection

  /// Restricts the database (and its WAL/SHM side files) to
  /// `completeUntilFirstUserAuthentication` and excludes it from backups. The cache contents are
  /// reproducible from the server, so there is no reason to ship them to iCloud.
  private static func applyFileProtection(databasePath: String) {
    let fm = FileManager.default
    for suffix in ["", "-wal", "-shm"] {
      let path = databasePath + suffix
      guard fm.fileExists(atPath: path) else { continue }
      #if os(iOS) || os(tvOS) || os(watchOS) || os(visionOS)
        try? fm.setAttributes(
          [.protectionKey: FileProtectionType.completeUntilFirstUserAuthentication],
          ofItemAtPath: path)
      #endif
      var url = URL(fileURLWithPath: path)
      var values = URLResourceValues()
      values.isExcludedFromBackup = true
      try? url.setResourceValues(values)
    }
  }

  // MARK: - Statement helpers

  private func storageError(_ code: Int, _ message: String) -> NSError {
    return NSError(
      domain: "StorageProvider", code: code, userInfo: [NSLocalizedDescriptionKey: message])
  }

  /// Returns the cached prepared statement stored in `slot`, preparing it on first use.
  /// Must be called on `queue`.
  private func prepared(_ slot: inout OpaquePointer?, _ sql: String, _ what: String) throws
    -> OpaquePointer
  {
    if let injected = injectedFailureCodeForTesting {
      injectedFailureCodeForTesting = nil
      throw SQLiteFailure(code: injected, what: "prepare \(what) statement")
    }
    if let stmt = slot { return stmt }
    var stmt: OpaquePointer?
    let rc = sqlite3_prepare_v2(db, sql, -1, &stmt, nil)
    guard rc == SQLITE_OK, let ready = stmt else {
      if let stmt = stmt { sqlite3_finalize(stmt) }
      throw SQLiteFailure(
        code: rc == SQLITE_OK ? SQLITE_ERROR : rc, what: "prepare \(what) statement")
    }
    slot = ready
    return ready
  }

  /// Resets a cached statement so it can be reused.
  private func recycle(_ stmt: OpaquePointer) {
    sqlite3_reset(stmt)
    sqlite3_clear_bindings(stmt)
  }

  /// Steps a write statement to completion.
  private func stepToDone(_ stmt: OpaquePointer, _ what: String) throws {
    let status = sqlite3_step(stmt)
    guard status == SQLITE_DONE else {
      throw SQLiteFailure(code: status, what: "execute \(what) statement")
    }
  }

  /// Deletes rows whose TTL has elapsed. Must be called on `queue`. Best effort: a failure here
  /// is reported by the next real operation.
  private func purgeExpiredLocked() {
    guard
      let stmt = try? prepared(
        &purgeStmt, "DELETE FROM aether_cache WHERE expires_at > 0 AND expires_at < ?;", "purge")
    else { return }
    defer { recycle(stmt) }
    sqlite3_bind_int64(stmt, 1, Int64(Date().timeIntervalSince1970))
    _ = sqlite3_step(stmt)
    writesSincePurge = 0
  }

  // MARK: - AetherStorageProvider

  public func getItem(namespace: String, key: String) throws -> Data? {
    return try perform {
      let stmt = try prepared(
        &getStmt,
        "SELECT value, expires_at FROM aether_cache WHERE namespace = ? AND key = ?;", "query")
      defer { recycle(stmt) }

      sqlite3_bind_text(stmt, 1, namespace, -1, SQLITE_TRANSIENT)
      sqlite3_bind_text(stmt, 2, key, -1, SQLITE_TRANSIENT)

      let status = sqlite3_step(stmt)
      switch status {
      case SQLITE_ROW:
        let expiresAt = sqlite3_column_int64(stmt, 1)
        let now = Int64(Date().timeIntervalSince1970)
        guard expiresAt == 0 || now < expiresAt else { return nil }
        // `sqlite3_column_blob` returns NULL for a zero-length blob as well as for SQL NULL; only
        // the column type tells them apart. An empty value stored must read back as empty, not
        // as missing.
        guard sqlite3_column_type(stmt, 0) != SQLITE_NULL else { return nil }
        let length = Int(sqlite3_column_bytes(stmt, 0))
        if length > 0, let bytes = sqlite3_column_blob(stmt, 0) {
          return Data(bytes: bytes, count: length)
        }
        return Data()
      case SQLITE_DONE:
        return nil
      default:
        throw SQLiteFailure(code: status, what: "execute query statement")
      }
    }
  }

  public func setItem(namespace: String, key: String, value: Data, ttlSecs: Int32) throws {
    try perform {
      let stmt = try prepared(
        &setStmt,
        "INSERT OR REPLACE INTO aether_cache (namespace, key, value, expires_at) "
          + "VALUES (?, ?, ?, ?);",
        "insert")
      defer { recycle(stmt) }

      let expiresAt = ttlSecs > 0 ? (Int64(Date().timeIntervalSince1970) + Int64(ttlSecs)) : 0
      sqlite3_bind_text(stmt, 1, namespace, -1, SQLITE_TRANSIENT)
      sqlite3_bind_text(stmt, 2, key, -1, SQLITE_TRANSIENT)
      sqlite3_bind_int64(stmt, 4, expiresAt)

      // Bind and step inside the closure so the buffer is guaranteed to outlive the bind; the
      // SQLITE_TRANSIENT destructor additionally makes SQLite take its own copy.
      let status: Int32 = value.withUnsafeBytes { raw -> Int32 in
        if let base = raw.baseAddress, !raw.isEmpty {
          sqlite3_bind_blob(stmt, 3, base, Int32(raw.count), SQLITE_TRANSIENT)
        } else {
          sqlite3_bind_zeroblob(stmt, 3, 0)
        }
        return sqlite3_step(stmt)
      }
      guard status == SQLITE_DONE else {
        throw SQLiteFailure(code: status, what: "execute insert statement")
      }

      writesSincePurge += 1
      if writesSincePurge >= Self.purgeInterval {
        purgeExpiredLocked()
      }
    }
  }

  public func removeItem(namespace: String, key: String) throws {
    try perform {
      let stmt = try prepared(
        &removeStmt, "DELETE FROM aether_cache WHERE namespace = ? AND key = ?;", "delete")
      defer { recycle(stmt) }

      sqlite3_bind_text(stmt, 1, namespace, -1, SQLITE_TRANSIENT)
      sqlite3_bind_text(stmt, 2, key, -1, SQLITE_TRANSIENT)
      try stepToDone(stmt, "delete")
    }
  }

  public func clearNamespace(namespace: String) throws {
    try perform {
      let stmt = try prepared(
        &clearStmt, "DELETE FROM aether_cache WHERE namespace = ?;", "clear namespace")
      defer { recycle(stmt) }

      sqlite3_bind_text(stmt, 1, namespace, -1, SQLITE_TRANSIENT)
      try stepToDone(stmt, "clear namespace")
    }
  }
}
