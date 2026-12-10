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

/// The Aether-only SwiftUI APIs, for Xcode and SourceKit-LSP autocomplete and type-checking when
/// authoring `.swift` screens compiled by `aether_swift_compiler`.
///
/// Everything else a screen uses is stock SwiftUI, AVKit and WebKit. Nothing here shadows a stock
/// type: each Aether view has its own name (`Video`, `ScriptCanvas`, `DataTable`, ...), so a stock
/// `VideoPlayer`, `Canvas` or `Table` always means Apple's. Each native view package's own views
/// live in its folder (`native_views/<pkg>/dialects/<Component>.swift`) and compile alongside this
/// file. `compilers/swiftui:aether_swift_dsl_build_test` and
/// `apps/aetherux/src/swiftui:showcase_typecheck_test` compile this file against the real iOS SDK.
import AVKit
import SwiftUI
import UIKit

// MARK: - Screen metadata

/// Declares a route's metadata: its `<title>`, description, and whether its scripts are trusted.
/// `offline: "eager"` caches the route's layout for offline paints.
@attached(peer)
public macro Screen(
  title: String = "",
  description: String = "",
  lang: String? = nil,
  dir: String? = nil,
  revalidateSeconds: Int? = nil,
  channels: [String] = [],
  offline: String? = nil,
  trusted: Bool = true,
  scriptModule: String? = nil
) = #externalMacro(module: "AetherSwiftMacros", type: "ScreenMacro")

/// Exposes the screen as an MCP App resource at `uri`.
@attached(peer)
public macro McpApp(
  uri: String,
  name: String = "",
  version: String = "1.0.0"
) = #externalMacro(module: "AetherSwiftMacros", type: "McpAppMacro")

// MARK: - Data property wrappers

/// A server-backed record whose fields read like properties (`product?.title`). Untyped
/// `@AetherEntity` / `@AetherEntitySet` properties hold these.
@dynamicMemberLookup
public struct AetherRecord: Identifiable {
  public var id: String
  public init(id: String) { self.id = id }
  public subscript(dynamicMember field: String) -> String? { nil }
}

/// Rows fetched from `url` under the cache key `id`: `$rows.reload(force:)` refetches.
@propertyWrapper
public struct AetherQuery<Value> {
  public struct Handle {
    public func reload(force: Bool = false) {}
    public func refresh(force: Bool = false) {}
  }
  private var value: Value?
  public var wrappedValue: Value { value! }
  public var projectedValue: Handle { Handle() }
  public init(_ id: String, url: String, initialValue: Value) {
    self.value = initialValue
  }
  public init(_ id: String, url: String) {
    self.value = nil
  }
}

extension AetherQuery where Value == [AetherRecord] {
  public init(_ id: String, url: String) {
    self.value = []
  }
}

/// One normalized entity, shared by every screen that reads the same `entityType` and `id`.
/// `$item.update([...], rollbackId:)` patches it optimistically.
///
/// A property wrapper's arguments can't read other properties, so an `id` that follows screen state
/// is a key path to it: `@AetherEntity("product", id: \ProductScreen.productId)`.
@propertyWrapper
public struct AetherEntity<Value> {
  public struct Handle {
    public func update(_ patch: [String: Any], rollbackId: String? = nil) {}
    public func remove() {}
    public func delete() {}
  }
  private var value: Value?
  public var wrappedValue: Value { value! }
  public var projectedValue: Handle { Handle() }
  public init(_ entityType: String, id: String, initialValue: Value) {
    self.value = initialValue
  }
  public init<Root>(_ entityType: String, id: KeyPath<Root, String>, initialValue: Value) {
    self.value = initialValue
  }
}

extension AetherEntity where Value == AetherRecord? {
  public init(_ entityType: String, id: String) {
    self.value = .some(nil)
  }
  public init<Root>(_ entityType: String, id: KeyPath<Root, String>) {
    self.value = .some(nil)
  }
}

/// A collection of normalized entities fetched from `fetchUrl`; `$items.reload(force:)` refetches.
@propertyWrapper
public struct AetherEntitySet<Value> {
  public struct Handle {
    public func reload(force: Bool = false) {}
    public func refresh(force: Bool = false) {}
  }
  private var value: Value?
  public var wrappedValue: Value { value! }
  public var projectedValue: Handle { Handle() }
  public init(
    _ id: String,
    fetchUrl: String,
    entityType: String = "item",
    staleTimeMs: Int = 0,
    initialValue: Value
  ) {
    self.value = initialValue
  }
  public init(_ id: String, fetchUrl: String, entityType: String = "item", staleTimeMs: Int = 0) {
    self.value = nil
  }
}

extension AetherEntitySet where Value == [AetherRecord] {
  public init(_ id: String, fetchUrl: String, entityType: String = "item", staleTimeMs: Int = 0) {
    self.value = []
  }
}

/// The value of experiment flag `name`, or `fallback` outside the experiment.
@propertyWrapper
public struct AetherExperiment<Value> {
  public var wrappedValue: Value
  public init(_ name: String, fallback: Value) {
    self.wrappedValue = fallback
  }
}

/// `@AppStorage` persists any `Codable` array in Aether
/// (`@AppStorage("todos") var todos: [Todo] = []`), stored as JSON.
extension Array: @retroactive RawRepresentable where Element: Codable {
  public init?(rawValue: String) {
    guard let data = rawValue.data(using: .utf8),
      let decoded = try? JSONDecoder().decode([Element].self, from: data)
    else { return nil }
    self = decoded
  }

  public var rawValue: String {
    guard let data = try? JSONEncoder().encode(self) else { return "[]" }
    return String(decoding: data, as: UTF8.self)
  }
}

// MARK: - Environment

/// Navigates between routes: `router.push("08_media", ["transition": "slide-left"])`.
public struct AetherRouter: Sendable {
  public func push(_ path: String, _ options: [String: String] = [:]) {}
  public func replace(_ path: String, _ options: [String: String] = [:]) {}
  public func back() {}
}

/// Switches the app's locale at runtime: `l10n.changeLocale("es")`, or `changeLocale()` to follow
/// the device again.
public struct AetherI18n: Sendable {
  public func changeLocale(_ locale: String? = nil) {}
}

/// Non-secret account display info exposed on `AetherAuth` (`sys.auth.account`).
public struct AetherAuthAccount: Sendable {
  public var id: String = ""
  public var displayName: String = ""
  public var email: String = ""
  public var avatarUrl: String = ""
  public init() {}
}

/// Authentication state and commands (`@Environment(\.aetherAuth) private var auth`).
public struct AetherAuth: Sendable {
  public var status: String = "unknown"
  public var account: AetherAuthAccount = AetherAuthAccount()
  public var accounts: [AetherAuthAccount] = []
  public init() {}
  public func signIn(_ options: [String: String] = [:]) {}
  public func signOut() {}
  public func switchAccount(_ accountId: String) {}
  public func refresh() {}
}

/// Push notification state and commands
/// (`@Environment(\.aetherNotifications) private var notifications`).
public struct AetherNotifications: Sendable {
  public var permission: String = "default"
  public var registered: Bool = false
  public init() {}
  public func requestPermission() {}
  public func register() {}
  public func unregister() {}
}

/// Foreground push event delivered to `.onNotification { event in ... }`.
public struct AetherNotificationEvent: Sendable {
  public var id: String = ""
  public var route: String = ""
  public var title: String = ""
  public var body: String = ""
  public init() {}
}

private struct AetherRouterKey: EnvironmentKey {
  static let defaultValue = AetherRouter()
}

private struct AetherI18nKey: EnvironmentKey {
  static let defaultValue = AetherI18n()
}

private struct AetherAuthKey: EnvironmentKey {
  static let defaultValue = AetherAuth()
}

private struct AetherNotificationsKey: EnvironmentKey {
  static let defaultValue = AetherNotifications()
}

private struct AetherPlatformKey: EnvironmentKey {
  static let defaultValue = "ios"
}

extension EnvironmentValues {
  /// `@Environment(\.aetherRouter) private var router`
  public var aetherRouter: AetherRouter {
    get { self[AetherRouterKey.self] }
    set { self[AetherRouterKey.self] = newValue }
  }

  /// The platform the screen runs on: `"ios"`, `"android"`, `"web"`, `"windows"` or `"flutter"`.
  /// `@Environment(\.platform) private var platform`
  public var platform: String {
    get { self[AetherPlatformKey.self] }
    set { self[AetherPlatformKey.self] = newValue }
  }

  /// `@Environment(\.aetherI18n) private var l10n`
  public var aetherI18n: AetherI18n {
    get { self[AetherI18nKey.self] }
    set { self[AetherI18nKey.self] = newValue }
  }

  /// `@Environment(\.aetherAuth) private var auth`
  public var aetherAuth: AetherAuth {
    get { self[AetherAuthKey.self] }
    set { self[AetherAuthKey.self] = newValue }
  }

  /// `@Environment(\.aetherNotifications) private var notifications`
  public var aetherNotifications: AetherNotifications {
    get { self[AetherNotificationsKey.self] }
    set { self[AetherNotificationsKey.self] = newValue }
  }
}

// MARK: - Localization

extension String {
  /// A catalog message with named ICU arguments:
  /// `String(localized: "cart.total", values: ["price": total])`. (Stock `String(localized:)` takes
  /// only interpolations, which have no names.)
  public init(localized key: String, values: [String: Any]) {
    self = key
  }

  /// A plural catalog message selected by `count`, with any other named arguments in `values`:
  /// `String(localized: "inbox.unread", count: n)`.
  public init(localized key: String, count: Int, values: [String: Any] = [:]) {
    self = key
  }
}

// MARK: - Device and host actions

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

public enum Aether {
  public enum router {
    public static func push(_ path: String, _ options: [String: String] = [:]) {}
    public static func replace(_ path: String, _ options: [String: String] = [:]) {}
    public static func back() {}
  }

  public enum clipboard {
    public static func writeText(_ text: String) {}
    public static func readText(_ onResult: (String) -> Void) {}
  }

  public enum camera {
    public static func scanQr(_ options: [String: String] = [:]) {}
    public static func pickImage(_ options: [String: String] = [:]) {}
  }

  public static func host(_ name: String, _ payload: [String: Any] = [:]) {}
  public static func share(_ options: [String: String]) {}
  public static func copyToClipboard(_ text: String) {}
  public static func toast(_ message: String) {}
  public static func haptic(_ style: String = "light") {}
  public static func openUrl(_ url: String) {}
  public static func debounce(_ ms: Int, _ action: () -> Void) {}
  public static func throttle(_ ms: Int, _ action: () -> Void) {}
  public static func delayed(_ ms: Int, _ action: () -> Void) {}
  /// Applies the server action (a JSON patch of entities and state) at `url`. With
  /// `rollbackOnError`, a failure undoes the optimistic `update(_:rollbackId:)` patches tagged
  /// `rollbackId`.
  public static func dispatchAction(
    _ url: String, rollbackOnError: Bool = false, rollbackId: String? = nil
  ) {}

  /// `try await Aether.dispatchAction(...)`: the same, finishing when the server answers and
  /// throwing when it fails.
  public static func dispatchAction(
    _ url: String, rollbackOnError: Bool = false, rollbackId: String? = nil
  ) async throws {}
}

// MARK: - Theme tokens

public enum AetherTheme {
  public enum colors {
    public static let background = Color("background")
    public static let surface = Color("surface")
    public static let surfaceSubtle = Color("surface-subtle")
    public static let surfaceElevated = Color("surface-elevated")
    public static let surfaceContainer = Color("surface-container")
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

  /// Extra line spacing for `.lineSpacing(_:)` (`--leading-*`).
  public enum leading {
    public static let tight: CGFloat = 1
    public static let snug: CGFloat = 2
    public static let normal: CGFloat = 4
    public static let relaxed: CGFloat = 6
  }

  /// Surface elevation shadows for `.shadow(_:)` (`--shadow-elevation-*`).
  public enum elevation {
    public static let level0 = AetherElevation(level: 0)
    public static let level1 = AetherElevation(level: 1)
    public static let level2 = AetherElevation(level: 2)
    public static let level3 = AetherElevation(level: 3)
  }
}

/// One of the theme's elevation shadows (`AetherTheme.elevation.level1`).
public struct AetherElevation: Sendable {
  public let level: Int
}

extension Color {
  public static let surface = AetherTheme.colors.surface
  public static let surfaceSubtle = AetherTheme.colors.surfaceSubtle
  public static let surfaceElevated = AetherTheme.colors.surfaceElevated
  public static let surfaceContainer = AetherTheme.colors.surfaceContainer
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

extension ShapeStyle where Self == Color {
  public static var surface: Color { AetherTheme.colors.surface }
  public static var surfaceSubtle: Color { AetherTheme.colors.surfaceSubtle }
  public static var surfaceElevated: Color { AetherTheme.colors.surfaceElevated }
  public static var surfaceContainer: Color { AetherTheme.colors.surfaceContainer }
  public static var border: Color { AetherTheme.colors.border }
  public static var text: Color { AetherTheme.colors.text }
  public static var textMuted: Color { AetherTheme.colors.textMuted }
  public static var textSecondary: Color { AetherTheme.colors.textSecondary }
  public static var primarySubtle: Color { AetherTheme.colors.primarySubtle }
  public static var onPrimary: Color { AetherTheme.colors.onPrimary }
  public static var accent: Color { AetherTheme.colors.accent }
  public static var accentSubtle: Color { AetherTheme.colors.accentSubtle }
  public static var success: Color { AetherTheme.colors.success }
  public static var successSubtle: Color { AetherTheme.colors.successSubtle }
  public static var warning: Color { AetherTheme.colors.warning }
  public static var warningSubtle: Color { AetherTheme.colors.warningSubtle }
  public static var error: Color { AetherTheme.colors.error }
  public static var errorSubtle: Color { AetherTheme.colors.errorSubtle }
}

extension Image {
  /// Renders an Aether cross-platform icon by identifier (e.g. `"material:rocket_launch"` or a
  /// custom SVG icon declared in `aether_app_config.json`).
  public init(aetherIcon name: String) {
    self.init(systemName: name)
  }
}

// MARK: - Modifiers

extension View {
  // A `global.css` class is written as a modifier named after it (`.tutorialCard()` for
  // `tutorial-card`); the app's own are generated next to its screens. These are the animation
  // utilities of Aether's base stylesheet (`core/styles/aether-components.css`).

  /// Fades the view in and out (`animate-pulse`), e.g. on a loading placeholder.
  public func animatePulse() -> some View { self }
  /// Spins the view (`animate-spin`).
  public func animateSpin() -> some View { self }
  /// Pings the view outward (`animate-ping`).
  public func animatePing() -> some View { self }
  /// Bounces the view (`animate-bounce`).
  public func animateBounce() -> some View { self }

  /// One of the theme's elevation shadows: `.shadow(AetherTheme.elevation.level2)`.
  public func shadow(_ elevation: AetherElevation) -> some View { self }

  /// Form-validation constraints on a `TextField` / `SecureField`.
  public func required(_ isRequired: Bool = true) -> some View { self }
  public func minLength(_ length: Int) -> some View { self }
  public func maxLength(_ length: Int) -> some View { self }
  public func pattern(_ regex: String) -> some View { self }

  /// Media-session remote track controls (`<Video>` / `<Audio>`).
  public func onNextTrack(_ action: @escaping () -> Void) -> some View { self }
  public func onPreviousTrack(_ action: @escaping () -> Void) -> some View { self }

  /// Foreground push notification callback (`"foreground": "action"`).
  public func onNotification(_ action: @escaping (AetherNotificationEvent) -> Void) -> some View {
    self
  }

  /// Limits (points) for the drag state this view's `DragGesture` writes; past them the value
  /// rubber-bands (the platform default on Apple) or clamps (STATE_SEMANTICS.md §31.2).
  public func dragBounds(
    minX: Double? = nil, maxX: Double? = nil, minY: Double? = nil, maxY: Double? = nil,
    behavior: AetherBoundsBehavior = .platform, rubberBandCoefficient: Double? = nil
  ) -> some View { self }

  /// Resting positions (points) for this view's drag state: on release the value springs to the
  /// snap point nearest where the fling would carry it, and the state named `indexKey` gets its
  /// index (§31.3).
  public func snapPoints(x: [Double] = [], y: [Double] = [], indexKey: String = "") -> some View {
    self
  }

  /// The spring a release (snap or rubber-band return) moves on. Default: the platform's.
  public func releaseSpring(_ animation: Animation) -> some View { self }

  /// Rotation limits (degrees) for this view's `RotateGesture` state, and what a pinch or rotation
  /// past its limits does: rubber band (the platform default) and spring back when the fingers
  /// lift, or clamp (§31.4).
  public func transformBounds(
    minRotation: Double? = nil, maxRotation: Double? = nil,
    behavior: AetherBoundsBehavior = .platform
  ) -> some View { self }
}

/// What a bounded drag does past its limits (`.dragBounds(behavior:)`).
public enum AetherBoundsBehavior: Sendable {
  /// Rubber band on Apple platforms, clamp elsewhere.
  case platform
  /// The value stops at the limit.
  case clamp
  /// The value moves past the limit with increasing resistance and springs back on release.
  case rubberBand
}

// MARK: - Button styles

/// The Aether button variants as one `PrimitiveButtonStyle`, so a style can follow state:
/// `.buttonStyle(isSelected ? .primary : .outline)`. A fixed style can be stock
/// (`.borderedProminent` is `primary`, `.bordered` is `secondary`, `.borderless` / `.plain` are
/// `ghost`).
public struct AetherButtonStyle: PrimitiveButtonStyle {
  public enum Variant: Sendable {
    case primary
    case secondary
    case outline
    case ghost
    case destructive
  }

  public let variant: Variant

  public init(_ variant: Variant) {
    self.variant = variant
  }

  @ViewBuilder
  public func makeBody(configuration: Configuration) -> some View {
    switch variant {
    case .primary:
      Button(configuration).buttonStyle(.borderedProminent)
    case .secondary:
      Button(configuration).buttonStyle(.bordered)
    case .outline:
      Button(configuration)
        .buttonStyle(.borderless)
        .padding(.horizontal, 12)
        .padding(.vertical, 6)
        .overlay(Capsule().stroke(Color.accentColor, lineWidth: 1))
    case .ghost:
      Button(configuration).buttonStyle(.borderless)
    case .destructive:
      Button(role: .destructive, action: configuration.trigger) { configuration.label }
        .buttonStyle(.borderedProminent)
    }
  }
}

extension PrimitiveButtonStyle where Self == AetherButtonStyle {
  public static var primary: AetherButtonStyle { AetherButtonStyle(.primary) }
  public static var secondary: AetherButtonStyle { AetherButtonStyle(.secondary) }
  public static var outline: AetherButtonStyle { AetherButtonStyle(.outline) }
  public static var ghost: AetherButtonStyle { AetherButtonStyle(.ghost) }
  public static var destructive: AetherButtonStyle { AetherButtonStyle(.destructive) }
}

// MARK: - Controls

/// `.toggleStyle(.checkbox)` on iOS too (SwiftUI's own checkbox style is macOS-only): a box that
/// fills with a checkmark when on.
public struct AetherCheckboxToggleStyle: ToggleStyle {
  public init() {}

  public func makeBody(configuration: Configuration) -> some View {
    Button {
      configuration.isOn.toggle()
    } label: {
      HStack(spacing: 8) {
        Image(systemName: configuration.isOn ? "checkmark.square.fill" : "square")
        configuration.label
      }
    }
    .buttonStyle(.plain)
  }
}

#if os(iOS)
  extension ToggleStyle where Self == AetherCheckboxToggleStyle {
    public static var checkbox: AetherCheckboxToggleStyle { AetherCheckboxToggleStyle() }
  }
#endif

extension DatePicker where Label == Text {
  /// A date picker bound to an ISO `"YYYY-MM-DD"` string, the form Aether state stores dates in.
  public init(_ title: String, selection: Binding<String>) {
    self.init(
      title,
      selection: Binding(
        get: {
          let f = DateFormatter()
          f.dateFormat = "yyyy-MM-dd"
          return f.date(from: selection.wrappedValue) ?? Date()
        },
        set: {
          let f = DateFormatter()
          f.dateFormat = "yyyy-MM-dd"
          selection.wrappedValue = f.string(from: $0)
        }
      ),
      displayedComponents: .date
    )
  }
}

extension Gauge
where
  Label == EmptyView, CurrentValueLabel == EmptyView, BoundsLabel == EmptyView,
  MarkedValueLabels == EmptyView
{
  /// A meter (`<meter>` on the web) whose bar is colored by zone: `low` and `high` bound the normal
  /// range and `optimum` says which end is good.
  public init(
    value: Double,
    in bounds: ClosedRange<Double> = 0...1,
    low: Double? = nil,
    high: Double? = nil,
    optimum: Double? = nil
  ) {
    self.init(value: value, in: bounds) { EmptyView() }
  }
}

// MARK: - Layout

/// A row that wraps its children onto new lines when they run out of width (CSS `flex-wrap`).
public struct FlowLayout: Layout {
  var spacing: CGFloat

  public init(spacing: CGFloat = 8) {
    self.spacing = spacing
  }

  public func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout ())
    -> CGSize
  {
    let maxWidth = proposal.width ?? .infinity
    var x: CGFloat = 0
    var y: CGFloat = 0
    var rowHeight: CGFloat = 0
    var width: CGFloat = 0
    for subview in subviews {
      let size = subview.sizeThatFits(.unspecified)
      if x > 0 && x + size.width > maxWidth {
        y += rowHeight + spacing
        x = 0
        rowHeight = 0
      }
      x += size.width + spacing
      rowHeight = max(rowHeight, size.height)
      width = max(width, x - spacing)
    }
    return CGSize(width: width, height: y + rowHeight)
  }

  public func placeSubviews(
    in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout ()
  ) {
    var x = bounds.minX
    var y = bounds.minY
    var rowHeight: CGFloat = 0
    for subview in subviews {
      let size = subview.sizeThatFits(.unspecified)
      if x > bounds.minX && x + size.width > bounds.maxX {
        y += rowHeight + spacing
        x = bounds.minX
        rowHeight = 0
      }
      subview.place(at: CGPoint(x: x, y: y), proposal: ProposedViewSize(size))
      x += size.width + spacing
      rowHeight = max(rowHeight, size.height)
    }
  }
}

// MARK: - Components

/// The style of a `Badge`: the Aether badge variants.
public enum BadgeVariant {
  case primary
  case secondary
  case outline
  case destructive
}

/// A small status label ("New", "3", "Beta"). SwiftUI has no badge view (`.badge(_:)` decorates
/// list rows and tab items only), so this one is Aether's own.
public struct Badge: View {
  let title: String
  let variant: BadgeVariant

  public init(_ title: String, variant: BadgeVariant = .primary) {
    self.title = title
    self.variant = variant
  }

  public var body: some View {
    Text(title)
      .font(.caption.weight(.semibold))
      .padding(.horizontal, 8)
      .padding(.vertical, 2)
      .background(Capsule().fill(variant == .outline ? Color.clear : Color.accentColor))
  }
}

/// A translated message from the app's catalogs whose `<b>` / `<link>` tags become `components`:
/// `AetherTrans("legal.terms", components: ["b": .bold, "link": .link("/terms")])`.
public struct AetherTrans: View {
  public enum Component {
    case bold
    case italic
    case underline
    case code
    case link(String)
  }

  let key: String

  public init(
    _ key: String,
    values: [String: Any] = [:],
    components: [String: Component] = [:]
  ) {
    self.key = key
  }

  public var body: some View { Text(LocalizedStringKey(key)) }
}

// MARK: - Boundaries and lazy subtrees

/// Streams `content` after the rest of the page: `fallback` renders until the data `content` reads
/// arrives (server streaming on the web, a placeholder on native).
public struct Suspense<Fallback: View, Content: View>: View {
  let content: Content

  public init(
    @ViewBuilder fallback: () -> Fallback,
    @ViewBuilder content: () -> Content
  ) {
    self.content = content()
  }

  public var body: some View { content }
}

/// Renders `fallback` instead of `content` when `content` fails to load or render.
public struct ErrorBoundary<Fallback: View, Content: View>: View {
  let content: Content

  public init(
    @ViewBuilder fallback: () -> Fallback,
    @ViewBuilder content: () -> Content
  ) {
    self.content = content()
  }

  public var body: some View { content }
}

/// A subtree fetched from `lazyTargetUrl` (or `src`: a route or `.pb` URL) when it scrolls into
/// view; `placeholder` shows until then.
public struct LazyView<Placeholder: View>: View {
  let placeholder: Placeholder

  public init(lazyTargetUrl: String, @ViewBuilder placeholder: () -> Placeholder) {
    self.placeholder = placeholder()
  }

  public init(src: String, @ViewBuilder placeholder: () -> Placeholder) {
    self.placeholder = placeholder()
  }

  public var body: some View { placeholder }
}

// MARK: - Media

/// Lock-screen and notification metadata for a `Video` or `Audio` session owner.
public struct MediaSession: Sendable {
  public init(
    title: String,
    artist: String? = nil,
    album: String? = nil,
    artwork: String? = nil
  ) {}
}

public enum MediaBackground: Sendable {
  case none
  case audio
}

public enum Pip: Sendable {
  case none
  case manual
  case auto
}

/// Imperative handle returned by `useVideo(_:)`: `player.enterPip()`, `player.play()`, etc.
public struct AetherVideoPlayer: Sendable {
  public init() {}
  public func play() {}
  public func pause() {}
  public func seek(_ seconds: Double) {}
  public func enterPip() {}
  public func exitPip() {}
  public func requestRemotePlayback() {}
}

public func useVideo(_ id: String) -> AetherVideoPlayer { AetherVideoPlayer() }

/// A video with a poster frame (`<video>` on the web, `AVPlayerViewController` on iOS). For a plain
/// player, stock `VideoPlayer(player: AVPlayer(url: ...))` works too; `Video` adds the poster,
/// `playsInline` and autoplay that `VideoPlayer` has no parameters for.
public struct Video: View {
  public init(
    id: String? = nil,
    url: String,
    poster: String? = nil,
    controls: Bool = true,
    playsInline: Bool = true,
    autoPlay: Bool = false,
    loop: Bool = false,
    muted: Bool = false,
    mediaSession: MediaSession? = nil,
    background: MediaBackground = .none,
    pip: Pip = .none,
    remotePlayback: Bool = false
  ) {}

  public var body: some View { Color.black }
}

/// An audio player with native playback controls (`<audio>` on the web).
public struct Audio: View {
  public init(
    id: String? = nil,
    url: String,
    controls: Bool = true,
    preload: String = "metadata",
    autoPlay: Bool = false,
    loop: Bool = false,
    muted: Bool = false,
    mediaSession: MediaSession? = nil,
    background: MediaBackground = .none
  ) {}

  public var body: some View { EmptyView() }
}

// MARK: - Graphics

/// An immediate-mode canvas drawn by a JavaScript `onDraw(ctx, frame)` function every frame
/// (`<canvas>` on the web, the AE2D renderer on native). `frame` carries `width`, `height`, `t`,
/// `dt`, `pointer` and `scratch`. For drawings described in Swift, use stock
/// `Canvas { context, size in ... }`.
public struct ScriptCanvas: View {
  public init(
    width: CGFloat? = nil,
    height: CGFloat? = nil,
    animate: Bool = false,
    targetFps: Int = 60,
    onDraw: String
  ) {}

  public var body: some View { Color.clear }
}

/// An SVG drawing with declarative `Svg*` children and SMIL animation (`SvgAnimate`). For static or
/// state-driven shapes, prefer stock `Canvas { context, size in ... }`.
public struct Svg<Content: View>: View {
  let content: Content

  public init(
    viewBox: String,
    width: String? = nil,
    height: String? = nil,
    @ViewBuilder content: () -> Content
  ) {
    self.content = content()
  }

  public var body: some View { ZStack { content } }
}

/// `<circle>`, with optional SMIL animations as children.
public struct SvgCircle<Content: View>: View {
  let content: Content

  public init(
    cx: Double,
    cy: Double,
    r: Double,
    fill: String? = nil,
    stroke: String? = nil,
    strokeWidth: Double? = nil,
    @ViewBuilder content: () -> Content = { EmptyView() }
  ) {
    self.content = content()
  }

  public var body: some View { content }
}

/// `<rect>`.
public struct SvgRect: View {
  public init(
    x: Double = 0,
    y: Double = 0,
    width: Double,
    height: Double,
    rx: Double? = nil,
    fill: String? = nil,
    stroke: String? = nil,
    strokeWidth: Double? = nil
  ) {}

  public var body: some View { EmptyView() }
}

/// `<line>`.
public struct SvgLine: View {
  public init(
    x1: Double,
    y1: Double,
    x2: Double,
    y2: Double,
    stroke: String? = nil,
    strokeWidth: Double? = nil
  ) {}

  public var body: some View { EmptyView() }
}

/// `<path>`.
public struct SvgPath: View {
  public init(d: String, fill: String? = nil, stroke: String? = nil, strokeWidth: Double? = nil) {}

  public var body: some View { EmptyView() }
}

/// `<text>`.
public struct SvgText: View {
  public init(
    _ text: String,
    x: Double,
    y: Double,
    fill: String? = nil,
    fontSize: Double? = nil,
    textAnchor: String? = nil
  ) {}

  public var body: some View { EmptyView() }
}

/// `<g>`.
public struct SvgGroup<Content: View>: View {
  let content: Content

  public init(transform: String? = nil, @ViewBuilder content: () -> Content) {
    self.content = content()
  }

  public var body: some View { content }
}

/// SMIL `<animate>` on the enclosing `Svg*` shape.
public struct SvgAnimate: View {
  public init(
    attributeName: String,
    values: String? = nil,
    from: String? = nil,
    to: String? = nil,
    dur: String,
    begin: String? = nil,
    repeatCount: String? = nil
  ) {}

  public var body: some View { EmptyView() }
}

// MARK: - Semantic data tables

/// A semantic data table (`<table>` on the web, with row and column headers for assistive
/// technology). Children: `TableCaption`, `ColGroup` / `Col`, `Thead` / `TableBody` /
/// `TableFooter`, each holding `DataTableRow`s of `TableHeader` / `TableCell`. (Stock SwiftUI
/// `Table` is a data-driven, macOS / iPadOS multi-column list; `Grid` lays out cells without table
/// semantics.)
public struct DataTable<Content: View>: View {
  let content: Content
  public init(@ViewBuilder content: () -> Content) { self.content = content() }
  public var body: some View { VStack(alignment: .leading, spacing: 0) { content } }
}

/// The table's title (`<caption>`).
public struct TableCaption: View {
  let text: String
  public init(_ text: String) { self.text = text }
  public var body: some View { Text(text) }
}

/// Column widths (`<colgroup>`): one `Col(width: "25%")` per column.
public struct ColGroup<Content: View>: View {
  let content: Content
  public init(@ViewBuilder content: () -> Content) { self.content = content() }
  public var body: some View { EmptyView() }
}

/// One column of a `ColGroup` (`<col>`), with its CSS width (`"30%"`).
public struct Col: View {
  public init(width: String? = nil, span: Int = 1) {}
  public var body: some View { EmptyView() }
}

/// The header rows (`<thead>`).
public struct Thead<Content: View>: View {
  let content: Content
  public init(@ViewBuilder content: () -> Content) { self.content = content() }
  public var body: some View { content }
}

/// The body rows (`<tbody>`).
public struct TableBody<Content: View>: View {
  let content: Content
  public init(@ViewBuilder content: () -> Content) { self.content = content() }
  public var body: some View { content }
}

/// The footer rows (`<tfoot>`).
public struct TableFooter<Content: View>: View {
  let content: Content
  public init(@ViewBuilder content: () -> Content) { self.content = content() }
  public var body: some View { content }
}

/// One row (`<tr>`).
public struct DataTableRow<Content: View>: View {
  let content: Content
  public init(@ViewBuilder content: () -> Content) { self.content = content() }
  public var body: some View { HStack { content } }
}

/// A header cell (`<th>`) for its column (`scope: "col"`) or row (`scope: "row"`).
public struct TableHeader: View {
  let text: String
  public init(_ text: String, scope: String? = nil, colSpan: Int = 1) { self.text = text }
  public var body: some View { Text(text).bold() }
}

/// A data cell (`<td>`).
public struct TableCell: View {
  let text: String
  public init(_ text: String, colSpan: Int = 1) { self.text = text }
  public var body: some View { Text(text) }
}

// MARK: - Native views (`native_views/`)

/// A barcode `CameraView` recognized.
public struct AetherBarcode {
  public var data: String?
  public var format: String?
}

/// A live camera preview (`native_views` camera): `onBarcodeScanned` gets each barcode it
/// recognizes, and `content` draws over the preview.
public struct CameraView<Content: View>: View {
  let content: Content

  public init(
    facing: String = "back",
    onBarcodeScanned: ((AetherBarcode) -> Void)? = nil,
    @ViewBuilder content: () -> Content = { EmptyView() }
  ) {
    self.content = content()
  }

  public var body: some View { ZStack { content } }
}

// MARK: - Code scanner (the CodeScanner package API)

/// What `scanMode` a `CodeScannerView` scans in.
public enum ScanMode: Equatable {
  /// Scan one code, then stop.
  case once
  /// Scan each distinct code once.
  case oncePerCode
  /// Keep scanning, reporting a code again after `scanInterval`.
  case continuous
  /// Keep scanning, never reporting the codes in `ignoredList`.
  case continuousExcept(ignoredList: Set<String>)
  /// Scan only when the user taps the shutter.
  case manual
}

/// A code `CodeScannerView` recognized.
public struct ScanResult {
  /// The decoded payload.
  public let string: String
  /// The symbology, e.g. `.qr`.
  public let type: AVMetadataObject.ObjectType
  /// The captured frame, when `requiresPhotoOutput` is set.
  public let image: UIImage?
  /// The code's corners in the frame.
  public let corners: [CGPoint]
}

/// Why `CodeScannerView` could not scan. Dismissing the scanner reports nothing.
public enum ScanError: Error {
  /// No camera is available.
  case badInput
  /// The camera cannot recognize codes.
  case badOutput
  /// The capture session failed to start.
  case initError(_ error: Error)
  /// The user denied camera access.
  case permissionDenied
}

/// A camera scanner for QR and other codes. Presented from `.sheet` / `.fullScreenCover`, it
/// opens the platform's system scanner; placed in a layout, it is a live viewfinder.
public struct CodeScannerView: View {
  public init(
    codeTypes: [AVMetadataObject.ObjectType],
    scanMode: ScanMode = .once,
    manualSelect: Bool = false,
    scanInterval: Double = 2.0,
    showViewfinder: Bool = false,
    requiresPhotoOutput: Bool = true,
    simulatedData: String = "",
    shouldVibrateOnSuccess: Bool = true,
    isTorchOn: Bool = false,
    isPaused: Bool = false,
    isGalleryPresented: Binding<Bool> = .constant(false),
    videoCaptureDevice: AVCaptureDevice? = AVCaptureDevice.default(for: .video),
    completion: @escaping (Result<ScanResult, ScanError>) -> Void
  ) {}

  public var body: some View { Color.black }
}
