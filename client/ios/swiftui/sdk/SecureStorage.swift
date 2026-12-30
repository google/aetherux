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
#if canImport(Security)
  import Security
#endif

/// One secret stored via `Aether.secureStorage`, scoped to exact lowercased hostnames.
public struct SecureStorageEntry: Equatable, Sendable, CustomStringConvertible,
  CustomDebugStringConvertible
{
  public let value: String
  public let allowedHosts: [String]

  public init(value: String, allowedHosts: [String]) {
    self.value = value
    self.allowedHosts = allowedHosts
  }

  public var description: String {
    "SecureStorageEntry(value: <redacted>, allowedHosts: \(allowedHosts))"
  }

  public var debugDescription: String { description }
}

/// Errors thrown by `SecureStorageBackend`. Messages never include any secret value.
public enum SecureStorageError: LocalizedError, Sendable {
  case unavailable(String)
  case keychainFailed(Int32)
  case invalidEntry

  public var errorDescription: String? {
    switch self {
    case .unavailable(let reason): return reason
    case .keychainFailed(let status): return "Keychain operation failed (status \(status))"
    case .invalidEntry: return "Corrupt secure storage entry"
    }
  }
}

/// Storage backend for `Aether.secureStorage`. Defaults to `KeychainSecureStorageBackend`.
/// Tests and hosts without Keychain entitlements may install `InMemorySecureStorageBackend`
/// on `SecureStorageRegistry.shared.backend`.
public protocol SecureStorageBackend: Sendable {
  func set(namespace: String, key: String, entry: SecureStorageEntry) throws
  func get(namespace: String, key: String) throws -> SecureStorageEntry?
  func has(namespace: String, key: String) throws -> Bool
  func remove(namespace: String, key: String) throws
}

/// In-memory `SecureStorageBackend` intended for headless unit tests and ephemeral hosts.
public final class InMemorySecureStorageBackend: SecureStorageBackend, @unchecked Sendable {
  private let lock = NSLock()
  private var items: [String: SecureStorageEntry] = [:]

  public init() {}

  private static func slot(namespace: String, key: String) -> String {
    "\(namespace.utf8.count):\(namespace):\(key)"
  }

  public func set(namespace: String, key: String, entry: SecureStorageEntry) throws {
    let s = Self.slot(namespace: namespace, key: key)
    lock.lock()
    items[s] = entry
    lock.unlock()
  }

  public func get(namespace: String, key: String) throws -> SecureStorageEntry? {
    let s = Self.slot(namespace: namespace, key: key)
    lock.lock()
    let val = items[s]
    lock.unlock()
    return val
  }

  public func has(namespace: String, key: String) throws -> Bool {
    let s = Self.slot(namespace: namespace, key: key)
    lock.lock()
    let present = items[s] != nil
    lock.unlock()
    return present
  }

  public func remove(namespace: String, key: String) throws {
    let s = Self.slot(namespace: namespace, key: key)
    lock.lock()
    items.removeValue(forKey: s)
    lock.unlock()
  }
}

/// Keychain-backed `SecureStorageBackend` using `kSecClassGenericPassword` with
/// `kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly`. Entries are scoped by bundle identifier,
/// length-prefixed namespace (including `sessionOrigin` when present), and key.
///
/// Note on macOS: without `kSecUseDataProtectionKeychain`, Keychain Services uses the legacy
/// file-based login keychain on unsigned/unentitled binaries (which may prompt or return
/// `errSecMissingEntitlement` in headless tests). Tests and sandboxed hosts without Keychain
/// entitlements should install `InMemorySecureStorageBackend` or a custom backend on
/// `SecureStorageRegistry.shared.backend`.
public final class KeychainSecureStorageBackend: SecureStorageBackend, @unchecked Sendable {
  public init() {}

  private static func serviceName() -> String {
    let bid = Bundle.main.bundleIdentifier ?? "com.google.aetherux"
    return "\(bid).aether.secureStorage"
  }

  private static func accountName(namespace: String, key: String) -> String {
    "\(namespace.utf8.count):\(namespace):\(key)"
  }

  public func set(namespace: String, key: String, entry: SecureStorageEntry) throws {
    #if canImport(Security)
      let dict: [String: Any] = ["v": entry.value, "h": entry.allowedHosts]
      let data = try JSONSerialization.data(withJSONObject: dict, options: [])
      let query: [String: Any] = [
        kSecClass as String: kSecClassGenericPassword,
        kSecAttrService as String: Self.serviceName(),
        kSecAttrAccount as String: Self.accountName(namespace: namespace, key: key),
      ]
      var addQuery = query
      addQuery[kSecValueData as String] = data
      addQuery[kSecAttrAccessible as String] = kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly
      let status = SecItemAdd(addQuery as CFDictionary, nil)
      if status == errSecDuplicateItem {
        let update: [String: Any] = [
          kSecValueData as String: data,
          kSecAttrAccessible as String: kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly,
        ]
        let updStatus = SecItemUpdate(query as CFDictionary, update as CFDictionary)
        guard updStatus == errSecSuccess else {
          throw SecureStorageError.keychainFailed(updStatus)
        }
        return
      }
      guard status == errSecSuccess else {
        throw SecureStorageError.keychainFailed(status)
      }
    #else
      throw SecureStorageError.unavailable("Security framework is unavailable on this platform")
    #endif
  }

  public func get(namespace: String, key: String) throws -> SecureStorageEntry? {
    #if canImport(Security)
      let query: [String: Any] = [
        kSecClass as String: kSecClassGenericPassword,
        kSecAttrService as String: Self.serviceName(),
        kSecAttrAccount as String: Self.accountName(namespace: namespace, key: key),
        kSecReturnData as String: true,
        kSecMatchLimit as String: kSecMatchLimitOne,
      ]
      var item: CFTypeRef?
      let status = SecItemCopyMatching(query as CFDictionary, &item)
      if status == errSecItemNotFound {
        return nil
      }
      guard status == errSecSuccess, let data = item as? Data else {
        throw SecureStorageError.keychainFailed(status)
      }
      guard let obj = try? JSONSerialization.jsonObject(with: data, options: []) as? [String: Any],
        let value = obj["v"] as? String,
        let hosts = obj["h"] as? [String]
      else {
        throw SecureStorageError.invalidEntry
      }
      return SecureStorageEntry(value: value, allowedHosts: hosts)
    #else
      throw SecureStorageError.unavailable("Security framework is unavailable on this platform")
    #endif
  }

  public func has(namespace: String, key: String) throws -> Bool {
    #if canImport(Security)
      let query: [String: Any] = [
        kSecClass as String: kSecClassGenericPassword,
        kSecAttrService as String: Self.serviceName(),
        kSecAttrAccount as String: Self.accountName(namespace: namespace, key: key),
        kSecMatchLimit as String: kSecMatchLimitOne,
      ]
      let status = SecItemCopyMatching(query as CFDictionary, nil)
      if status == errSecItemNotFound {
        return false
      }
      guard status == errSecSuccess else {
        throw SecureStorageError.keychainFailed(status)
      }
      return true
    #else
      throw SecureStorageError.unavailable("Security framework is unavailable on this platform")
    #endif
  }

  public func remove(namespace: String, key: String) throws {
    #if canImport(Security)
      let query: [String: Any] = [
        kSecClass as String: kSecClassGenericPassword,
        kSecAttrService as String: Self.serviceName(),
        kSecAttrAccount as String: Self.accountName(namespace: namespace, key: key),
      ]
      let status = SecItemDelete(query as CFDictionary)
      guard status == errSecSuccess || status == errSecItemNotFound else {
        throw SecureStorageError.keychainFailed(status)
      }
    #else
      throw SecureStorageError.unavailable("Security framework is unavailable on this platform")
    #endif
  }
}

/// Shared registry holding the active `SecureStorageBackend` and validation helpers.
public final class SecureStorageRegistry: @unchecked Sendable {
  public static let shared = SecureStorageRegistry()

  /// Dedicated serial queue ensuring FIFO ordering across Keychain operations and async
  /// `httpFetch` secret resolution (avoiding `SecItemAdd` → `SecItemUpdate` vs `remove` races).
  internal static let queue = DispatchQueue(
    label: "com.google.aetherux.secureStorage", qos: .userInitiated)

  internal static let maxKeyBytes = 64
  internal static let maxValueBytes = 16 * 1024
  internal static let maxAllowedHosts = 32
  internal static let maxHostBytes = 253
  internal static let maxSecretHeaders = 16
  internal static let maxHeaderNameBytes = 128
  internal static let maxPrefixBytes = 128

  private static let forbiddenSecretHeaders: Set<String> = [
    "cookie", "host", "origin", "referer", "set-cookie", "set-cookie2",
    "connection", "content-length", "transfer-encoding", "keep-alive",
    "te", "trailer", "upgrade", "expect",
  ]

  private static let tokenPunctuation: Set<UInt8> = Set("!#$%&'*+-.^_`|~".utf8)
  private static let rejectedHostBytes: Set<UInt8> = Set("*/\\?#@;,%".utf8)

  private let lock = NSLock()
  private var _backend: any SecureStorageBackend = KeychainSecureStorageBackend()

  public var backend: any SecureStorageBackend {
    get {
      lock.lock()
      defer { lock.unlock() }
      return _backend
    }
    set {
      lock.lock()
      _backend = newValue
      lock.unlock()
    }
  }

  private init() {}

  internal static func namespace(sessionOrigin: String?) -> String {
    let bid = Bundle.main.bundleIdentifier ?? "com.google.aetherux"
    let originTag: String
    if let origin = sessionOrigin {
      originTag = "s:\(origin.utf8.count):\(origin)"
    } else {
      originTag = "h:"
    }
    return "\(bid.utf8.count):\(bid):\(originTag)"
  }

  internal static func isValidKey(_ key: String) -> Bool {
    let bytes = Array(key.utf8)
    guard !bytes.isEmpty, bytes.count <= maxKeyBytes else { return false }
    for b in bytes {
      let ok =
        (b >= 0x30 && b <= 0x39)
        || (b >= 0x41 && b <= 0x5A)
        || (b >= 0x61 && b <= 0x7A)
        || b == 0x2E || b == 0x5F || b == 0x2D
      if !ok { return false }
    }
    return true
  }

  internal static func isPrintableAscii(_ value: String) -> Bool {
    value.utf8.allSatisfy { $0 >= 0x20 && $0 <= 0x7E }
  }

  internal static func redactSecrets(_ message: String, secrets: [String]) -> String {
    guard !secrets.isEmpty, !message.isEmpty else { return message }
    var out = message
    for secret in secrets.filter({ !$0.isEmpty }).sorted(by: { $0.utf8.count > $1.utf8.count }) {
      if out.contains(secret) {
        out = out.replacingOccurrences(of: secret, with: "[REDACTED]")
      }
    }
    return out
  }

  internal static func normalizeHost(_ raw: String) -> String? {
    let bytes = Array(raw.utf8)
    guard !bytes.isEmpty, bytes.count <= maxHostBytes else { return nil }
    for b in bytes {
      if b <= 0x20 || b >= 0x7F || rejectedHostBytes.contains(b) {
        return nil
      }
    }
    let lower = raw.lowercased()
    if lower.hasPrefix("[") || lower.hasSuffix("]") {
      guard lower.hasPrefix("[") && lower.hasSuffix("]") else { return nil }
      let inner = String(lower.dropFirst().dropLast())
      return inner == "::1" ? "::1" : nil
    }
    if lower == "::1" {
      return "::1"
    }
    if lower.contains(":") || lower.contains("[") || lower.contains("]") {
      return nil
    }
    if lower.hasPrefix(".") || lower.hasSuffix(".") || lower.contains("..") {
      return nil
    }
    for b in lower.utf8 {
      let ok = (b >= 0x30 && b <= 0x39) || (b >= 0x61 && b <= 0x7A) || b == 0x2E || b == 0x2D
      if !ok { return nil }
    }
    return lower
  }

  internal static func isValidHeaderToken(_ name: String) -> Bool {
    let bytes = Array(name.utf8)
    guard !bytes.isEmpty, bytes.count <= maxHeaderNameBytes else { return false }
    for b in bytes {
      let ok =
        (b >= 0x30 && b <= 0x39)
        || (b >= 0x41 && b <= 0x5A)
        || (b >= 0x61 && b <= 0x7A)
        || tokenPunctuation.contains(b)
      if !ok { return false }
    }
    return true
  }

  internal static func isForbiddenSecretHeader(_ lower: String) -> Bool {
    forbiddenSecretHeaders.contains(lower) || lower.hasPrefix("proxy-") || lower.hasPrefix("sec-")
  }
}
