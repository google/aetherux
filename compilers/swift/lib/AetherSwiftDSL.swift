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

/// Lightweight SwiftUI + Aether DSL stub declarations for Xcode and SourceKit-LSP
/// editor autocomplete when authoring `.swift` screens compiled by `aether_swift_compiler`.
import SwiftUI

@attached(peer)
public macro Screen(
  title: String = "",
  description: String = "",
  trusted: Bool = true,
  scriptModule: String? = nil
) = #externalMacro(module: "AetherSwiftMacros", type: "ScreenMacro")

@attached(peer)
public macro McpApp(
  uri: String,
  name: String = "",
  version: String = "1.0.0"
) = #externalMacro(module: "AetherSwiftMacros", type: "McpAppMacro")

@propertyWrapper
public struct AetherQuery<Value> {
  public struct Handle {
    public func reload(force: Bool = false) {}
    public func refresh(force: Bool = false) {}
  }
  public var wrappedValue: Value
  public var projectedValue: Handle { Handle() }
  public init(_ id: String, url: String, initialValue: Value) {
    self.wrappedValue = initialValue
  }
}

@propertyWrapper
public struct AetherEntity<Value> {
  public struct Handle {
    public func update(_ patch: [String: Any], rollbackId: String? = nil) {}
    public func remove() {}
    public func delete() {}
  }
  public var wrappedValue: Value
  public var projectedValue: Handle { Handle() }
  public init(_ entityType: String, id: String, initialValue: Value) {
    self.wrappedValue = initialValue
  }
}

@propertyWrapper
public struct AetherEntitySet<Value> {
  public struct Handle {
    public func reload(force: Bool = false) {}
    public func refresh(force: Bool = false) {}
  }
  public var wrappedValue: Value
  public var projectedValue: Handle { Handle() }
  public init(
    _ id: String,
    fetchUrl: String,
    entityType: String = "item",
    staleTimeMs: Int = 0,
    initialValue: Value
  ) {
    self.wrappedValue = initialValue
  }
}

@propertyWrapper
public struct AetherExperiment<Value> {
  public var wrappedValue: Value
  public init(_ name: String, fallback: Value) {
    self.wrappedValue = fallback
  }
}

public enum AetherHapticStyle: String {
  case light
  case medium
  case heavy
  case success
  case warning
  case error
  case selection
}

public func haptic(_ style: AetherHapticStyle = .light) {}
public func haptic(_ style: String) {}

public enum AetherTheme {
  public enum colors {
    public static let background = Color("background")
    public static let surface = Color("surface")
    public static let surfaceSubtle = Color("surface-subtle")
    public static let surfaceElevated = Color("surface-elevated")
    public static let primary = Color("primary")
    public static let primarySubtle = Color("primary-subtle")
    public static let onPrimary = Color("on-primary")
    public static let accent = Color("accent")
    public static let accentSubtle = Color("accent-subtle")
    public static let text = Color("text")
    public static let textMuted = Color("text-muted")
    public static let textSecondary = Color("text-muted")
    public static let border = Color("border")
    public static let success = Color("success")
    public static let successSubtle = Color("success-subtle")
    public static let warning = Color("warning")
    public static let warningSubtle = Color("warning-subtle")
    public static let error = Color("error")
    public static let errorSubtle = Color("error-subtle")
  }
}

public enum Aether {
  public enum router {
    public static func push(_ path: String) {}
    public static func replace(_ path: String) {}
    public static func back() {}
  }

  public static func host(_ name: String, _ payload: [String: Any] = [:]) {}
  public static func copyToClipboard(_ text: String) {}
  public static func toast(_ message: String) {}
  public static func haptic(_ style: String = "light") {}
  public static func openUrl(_ url: String) {}
}

extension Color {
  public static let surface = AetherTheme.colors.surface
  public static let surfaceSubtle = AetherTheme.colors.surfaceSubtle
  public static let surfaceElevated = AetherTheme.colors.surfaceElevated
  public static let background = AetherTheme.colors.background
  public static let border = AetherTheme.colors.border
  public static let text = AetherTheme.colors.text
  public static let textMuted = AetherTheme.colors.textMuted
  public static let textSecondary = AetherTheme.colors.textSecondary
  public static let primarySubtle = AetherTheme.colors.primarySubtle
  public static let onPrimary = AetherTheme.colors.onPrimary
  public static let accent = AetherTheme.colors.accent
  public static let accentSubtle = AetherTheme.colors.accentSubtle
  public static let success = AetherTheme.colors.success
  public static let successSubtle = AetherTheme.colors.successSubtle
  public static let warning = AetherTheme.colors.warning
  public static let warningSubtle = AetherTheme.colors.warningSubtle
  public static let error = AetherTheme.colors.error
  public static let errorSubtle = AetherTheme.colors.errorSubtle

  public init(hex: UInt64, opacity: Double = 1.0) {
    let r = Double((hex >> 16) & 0xFF) / 255.0
    let g = Double((hex >> 8) & 0xFF) / 255.0
    let b = Double(hex & 0xFF) / 255.0
    self.init(red: r, green: g, blue: b, opacity: opacity)
  }
}

extension View {
  public func required(_ isRequired: Bool = true) -> some View { self }
  public func minLength(_ length: Int) -> some View { self }
  public func maxLength(_ length: Int) -> some View { self }
  public func pattern(_ regex: String) -> some View { self }
}
