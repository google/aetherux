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

@file:Suppress("PackageName")

package com.google.aetherux.render

import android.content.ContentValues
import android.content.Context
import android.database.sqlite.SQLiteDatabase
import android.database.sqlite.SQLiteOpenHelper
import androidx.annotation.Keep

/**
 * Platform-native storage provider implementation for Android utilizing system-provided SQLite
 * database. Completely replaces the statically linked rusqlite engine, reducing SDK footprint by
 * ~3.5MB. Annotated with @Keep to prevent R8/ProGuard from stripping methods invoked via FFI.
 */
@Keep
class StorageProvider(context: Context) : SQLiteOpenHelper(context, "aether_store.db", null, 1) {

  init {
    // Enable Write-Ahead Logging (WAL) to support concurrent background thread reads during writes
    setWriteAheadLoggingEnabled(true)
  }

  override fun onCreate(db: SQLiteDatabase) {
    db.execSQL(
      """
            CREATE TABLE IF NOT EXISTS storage (
                namespace TEXT,
                key TEXT,
                value BLOB,
                expires_at INTEGER,
                PRIMARY KEY (namespace, key)
            )
        """
    )
    db.execSQL("CREATE INDEX IF NOT EXISTS idx_expiry ON storage (expires_at)")
  }

  override fun onUpgrade(db: SQLiteDatabase, oldVersion: Int, newVersion: Int) {
    // Schema migrations would be handled here
  }

  @Keep
  fun getItem(namespace: String, key: String): ByteArray? {
    val db = readableDatabase
    val now = System.currentTimeMillis() / 1000
    db
      .rawQuery(
        "SELECT value FROM storage WHERE namespace = ? AND key = ? AND (expires_at = -1 OR expires_at > ?)",
        arrayOf(namespace, key, now.toString()),
      )
      .use { cursor ->
        if (cursor.moveToFirst()) {
          return cursor.getBlob(0)
        }
      }
    return null
  }

  @Keep
  fun setItem(namespace: String, key: String, value: ByteArray, ttlSecs: Int) {
    val db = writableDatabase
    val expiresAt = if (ttlSecs >= 0) (System.currentTimeMillis() / 1000) + ttlSecs else -1L

    val values =
      ContentValues().apply {
        put("namespace", namespace)
        put("key", key)
        put("value", value)
        put("expires_at", expiresAt)
      }
    db.insertWithOnConflict("storage", null, values, SQLiteDatabase.CONFLICT_REPLACE)
  }

  @Keep
  fun removeItem(namespace: String, key: String) {
    val db = writableDatabase
    db.delete("storage", "namespace = ? AND key = ?", arrayOf(namespace, key))
  }

  @Keep
  fun clearNamespace(namespace: String) {
    val db = writableDatabase
    db.delete("storage", "namespace = ?", arrayOf(namespace))
  }
}
