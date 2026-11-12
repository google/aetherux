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
import SwiftUI

#if canImport(UIKit)
  import UIKit
#endif

/// Typed accessors for form controls, design-system variants and declarative navigation.
///
/// The iOS counterpart to Android's `UpbTreeControls.kt`, and a deliberate companion to
/// `UpbTree.swift` rather than an extension of it: these reads are all "enum field ->
/// platform widget configuration", they share one decoding idiom, and keeping them in one
/// place makes it obvious at a glance which typed fields the renderer actually honours.
///
/// Every read goes straight to the generated `UpbNode` arena accessor. Nothing here consults
/// `component_props` or `custom_styles`; a missing typed field is a schema/compiler gap, not
/// something to paper over with a map lookup.
///
/// ## Why the enums below are mirrored by hand
///
/// Android decodes each wire number through the generated proto enum
/// (`InputType.forNumber(n) ?: UNSPECIFIED`), so it cannot drift from `layout.proto`. The SDK
/// links no protobuf runtime at all -- no SwiftProtobuf, no generated `AetherProtocol` module;
/// messages it needs are decoded by `ClientProtocol.swift` through the Rust core -- so there is
/// no generated Swift enum to decode through. The mirrors below therefore carry explicit wire
/// numbers and cite their source lines. The enums `ClientProtocol.swift` uses (command types,
/// transitions, SVG element types, ...) are mirrored here too, under the same guard.
///
/// That hand-mirroring is a real (small) divergence from Android, so it is guarded rather than
/// trusted: `//...:core:verify_node_accessors` parses `layout.proto` and fails the build if any
/// enum here drifts from the schema. Add a case to the proto without adding it here and the
/// build breaks with the missing name.
///
/// Unknown wire numbers decode to `.unspecified`, matching Android's `?: UNSPECIFIED` and
/// giving a forward-compatible client the "the author said nothing, apply the default"
/// behaviour rather than a crash.

// MARK: - Mirrored proto enums

/// `layout.proto:211-225` `InputType`. Kind of value an input collects.
public enum InputType: Int32 {
  case unspecified = 0
  case text = 1
  case password = 2
  case email = 3
  case number = 4
  case phone = 5
  case url = 6
  case search = 7
  case date = 8
  case time = 9
  case dateTime = 10
  case color = 11
  case file = 12
}

/// `layout.proto:2258-2268` `InputMode`. Override for software keyboard layout.
public enum InputMode: Int32 {
  case unspecified = 0
  case none = 1
  case text = 2
  case decimal = 3
  case numeric = 4
  case tel = 5
  case search = 6
  case email = 7
  case url = 8
}

/// `layout.proto:2270-2279` `EnterKeyHint`. Override for software keyboard return key.
public enum EnterKeyHint: Int32 {
  case unspecified = 0
  case enter = 1
  case done = 2
  case go = 3
  case next = 4
  case previous = 5
  case search = 6
  case send = 7
}

/// `layout.proto:333-337` `LoadingStrategy`. Resource fetch timing strategy.
public enum LoadingStrategy: Int32 {
  case unspecified = 0
  case eager = 1
  case lazy = 2
}

/// `layout.proto:178-185` `ComponentVariant`.
public enum ComponentVariant: Int32 {
  case unspecified = 0
  case primary = 1
  case secondary = 2
  case outline = 3
  case ghost = 4
  case destructive = 5
}

/// `layout.proto:187-194` `ComponentSize`.
public enum ComponentSize: Int32 {
  case unspecified = 0
  case xs = 1
  case sm = 2
  case md = 3
  case lg = 4
  case xl = 5
}

/// `layout.proto` `IconFill`: which variant of an icon's glyph is drawn.
public enum IconFill: Int32 {
  case unspecified = 0
  case outline = 1
  case filled = 2
}

/// `layout.proto` `ProgressStyle`: a PROGRESS node's bar or ring.
public enum ProgressStyle: Int32 {
  case linear = 0
  case circular = 1
}

/// `layout.proto:306-312` `TargetContext`.
public enum TargetContext: Int32 {
  case unspecified = 0
  case current = 1
  case new = 2
}

/// `layout.proto:331-345` `PrefetchStrategy`.
public enum PrefetchStrategy: Int32 {
  case unspecified = 0
  case none = 1
  case hover = 2
  case viewport = 3
}

/// `ListMarkerStyle`. `<ol type>` / `<ul type>` marker glyph.
public enum ListMarkerStyle: Int32 {
  case unspecified = 0
  case decimal = 1
  case lowerAlpha = 2
  case upperAlpha = 3
  case lowerRoman = 4
  case upperRoman = 5
  case disc = 6
  case circle = 7
  case square = 8
  case none = 9
}

/// `FormEncType`. `<form encType>` / `<button formEncType>` request body encoding.
public enum FormEncType: Int32 {
  case unspecified = 0
  case json = 1
  // 2 is reserved (the removed `FORM_ENC_TYPE_PROTOBUF`).
  case urlEncoded = 3
  case multipart = 4
  case textPlain = 5
}

/// `layout.proto:951-981` `CommandType`. Which typed command a `Command` carries.
public enum CommandType: Int32 {
  case setState = 0
  case toggleState = 1
  case navigate = 2
  case delayed = 3
  case parallel = 4
  case serverAction = 5
  case fetchResource = 6
  case invalidateResources = 7
  case focusNode = 8
  case blurNode = 9
  case scrollIntoView = 10
  case scrollNode = 11
  case mediaControl = 12
  case dialog = 13
  case toggleClass = 14
  case setMetadata = 15
  case haptic = 16
  case clipboard = 17
  case share = 18
  case camera = 19
  case serializeForm = 20
  case batch = 21
  case setLocale = 22
  case patchEntities = 23
  case invokeHostFunction = 24
  case conditional = 25
  case setTimer = 26
  case cancelTimer = 27
  case forEach = 28
  case `let` = 29
  case auth = 30
  case notifications = 31
}

/// `layout.proto:412-423` `ScreenTransition`. Animation between screens on navigation.
public enum ScreenTransition: Int32 {
  case unspecified = 0
  case fade = 1
  case slideLeft = 2
  case slideRight = 3
  case zoom = 4
  case none = 5
}

/// `layout.proto:1123-1130` `MediaCommand`. Playback control a MEDIA_CONTROL command applies.
public enum MediaCommand: Int32 {
  case play = 0
  case pause = 1
  case stop = 2
  case seek = 3
  case setMuted = 4
  case setVolume = 5
  case setPlaybackRate = 6
  case togglePlay = 7
  case toggleMute = 8
  case seekRelative = 9
  case enterFullscreen = 10
  case exitFullscreen = 11
  case toggleFullscreen = 12
  case enterPip = 13
  case exitPip = 14
  case requestRemotePlayback = 15
}

/// `layout.proto:1166-1175` `HapticPattern`. Feedback pattern a HAPTIC command plays.
public enum HapticPattern: Int32 {
  case selection = 0
  case impactLight = 1
  case impactMedium = 2
  case impactHeavy = 3
  case notificationSuccess = 4
  case notificationWarning = 5
  case notificationError = 6
  case custom = 7
}

/// `layout.proto:79-202` `SemanticTag`. The HTML element a node stands for.
public enum SemanticTag: Int32 {
  case unspecified = 0
  case div = 1
  case main = 2
  case header = 3
  case footer = 4
  case nav = 5
  case section = 6
  case article = 7
  case aside = 8
  case address = 9
  case hgroup = 10
  case search = 11
  case form = 12
  case fieldset = 13
  case legend = 14
  case span = 15
  case p = 16
  case blockquote = 17
  case pre = 18
  case code = 19
  case h1 = 20
  case h2 = 21
  case h3 = 22
  case h4 = 23
  case h5 = 24
  case h6 = 25
  case strong = 26
  case b = 27
  case em = 28
  case i = 29
  case u = 30
  case s = 31
  case del = 32
  case ins = 33
  case small = 34
  case mark = 35
  case kbd = 36
  case samp = 37
  case `var` = 38
  case abbr = 39
  case cite = 40
  case dfn = 41
  case time = 42
  case data = 43
  case sub = 44
  case sup = 45
  case q = 46
  case wbr = 47
  case bdi = 48
  case bdo = 49
  case ruby = 50
  case rt = 51
  case rp = 52
  case br = 53
  case hr = 54
  case ul = 55
  case ol = 56
  case li = 57
  case dl = 58
  case dt = 59
  case dd = 60
  case dialog = 61
  case details = 62
  case summary = 63
  case progress = 64
  case meter = 65
  case output = 66
  case label = 67
  case datalist = 68
  case optgroup = 69
  case option = 70
  case textarea = 71
  case select = 72
  case table = 73
  case thead = 74
  case tbody = 75
  case tfoot = 76
  case tr = 77
  case th = 78
  case td = 79
  case caption = 80
  case colgroup = 81
  case col = 82
  case a = 83
  case img = 84
  case video = 85
  case audio = 86
  case iframe = 87
  case canvas = 88
  case figure = 89
  case figcaption = 90
  case menu = 91
  case picture = 92
  case source = 93
  case math = 94
  case template = 95
  case slot = 96
  case html = 97
  case head = 98
  case body = 99
  case title = 100
  case style = 101
  case button = 102
  case input = 103
  case track = 104
  case map = 105
  case area = 106
  case embed = 107
  case object = 108
  case param = 109
}

/// `layout.proto:2177-2182` `AnimationDirection`. CSS `animation-direction`.
public enum AnimationDirection: Int32 {
  case normal = 0
  case reverse = 1
  case alternate = 2
  case alternateReverse = 3
}

/// `layout.proto:2170-2175` `AnimationRepeatMode`. How often a node animation repeats.
public enum AnimationRepeatMode: Int32 {
  case unspecified = 0
  case once = 1
  case infinite = 2
  case count = 3
}

/// `layout.proto:287-292` `ButtonType`. HTML `<button type>`.
public enum ButtonType: Int32 {
  case unspecified = 0
  case button = 1
  case submit = 2
  case reset = 3
}

/// `layout.proto:1958-1968` `MatchMode`. How a filtered list matches its query.
public enum MatchMode: Int32 {
  case unspecified = 0
  case substring = 1
  case prefix = 2
  case exact = 3
}

/// `layout.proto:641-646` `TextTransform`. CSS `text-transform`.
public enum TextTransform: Int32 {
  case none = 0
  case uppercase = 1
  case lowercase = 2
  case capitalize = 3
}

/// `layout.proto:635-639` `TextDecoration`. CSS `text-decoration-line`.
public enum TextDecoration: Int32 {
  case none = 0
  case underline = 1
  case lineThrough = 2
}

/// `layout.proto:353-357` `CameraFacing`. Which camera a camera view opens.
public enum CameraFacing: Int32 {
  case unspecified = 0
  case back = 1
  case front = 2
}

/// `layout.proto:811-831` `SvgElementType`. The SVG element an `SvgElement` describes.
public enum SvgElementType: Int32 {
  case unspecified = 0
  case svg = 1
  case line = 2
  case rect = 3
  case circle = 4
  case ellipse = 5
  case path = 6
  case polyline = 7
  case polygon = 8
  case text = 9
  case tspan = 10
  case g = 11
  case defs = 12
  case linearGradient = 13
  case radialGradient = 14
  case stop = 15
  case clipPath = 16
  case animate = 17
  case animateTransform = 18
}

/// `layout.proto` `SurfaceMaterial`. Platform-adaptive surface material & translucency effect.
public enum SurfaceMaterial: Int32 {
  case unspecified = 0
  case none = 1
  case ultraThin = 2
  case thin = 3
  case regular = 4
  case thick = 5
  case chrome = 6
  case liquidGlass = 7
  case liquidGlassClear = 8
  case tonal = 9
}

/// `layout.proto:724-728` `StackDirection`. Flex axis of a STACK.
public enum StackDirection: Int32 {
  case unspecified = 0
  case horizontal = 1
  case vertical = 2
}

public let STACK_DIRECTION_UNSPECIFIED: Int32 = StackDirection.unspecified.rawValue
public let STACK_DIRECTION_HORIZONTAL: Int32 = StackDirection.horizontal.rawValue
public let STACK_DIRECTION_VERTICAL: Int32 = StackDirection.vertical.rawValue

// The mirrors are plain values; they cross actors inside the `Client*` messages
// (`ClientProtocol.swift`).
extension InputType: Sendable {}
extension InputMode: Sendable {}
extension EnterKeyHint: Sendable {}
extension LoadingStrategy: Sendable {}
extension ComponentVariant: Sendable {}
extension ComponentSize: Sendable {}
extension TargetContext: Sendable {}
extension PrefetchStrategy: Sendable {}
extension ListMarkerStyle: Sendable {}
extension FormEncType: Sendable {}
extension CommandType: Sendable {}
extension ScreenTransition: Sendable {}
extension MediaCommand: Sendable {}
extension HapticPattern: Sendable {}
extension SemanticTag: Sendable {}
extension AnimationDirection: Sendable {}
extension AnimationRepeatMode: Sendable {}
extension ButtonType: Sendable {}
extension MatchMode: Sendable {}
extension TextTransform: Sendable {}
extension TextDecoration: Sendable {}
extension CameraFacing: Sendable {}
extension SvgElementType: Sendable {}
extension SurfaceMaterial: Sendable {}
extension StackDirection: Sendable {}

// MARK: - Text entry

extension UpbNode {
  /// `input_type`; `.unspecified` when unset.
  public func inputTypeVal(vp: Int64) -> InputType {
    guard isValid else { return .unspecified }
    return InputType(rawValue: inputType(vp: vp)) ?? .unspecified
  }

  public func effectiveInputTypeVal(vp: Int64) -> InputType {
    return inputTypeVal(vp: vp)
  }

  /// `input_mode` override for software keyboard layout.
  public func inputModeVal(vp: Int64) -> InputMode {
    guard isValid else { return .unspecified }
    return InputMode(rawValue: inputMode(vp: vp)) ?? .unspecified
  }

  /// `enter_key_hint` override for software keyboard return key.
  public func enterKeyHintVal(vp: Int64) -> EnterKeyHint {
    guard isValid else { return .unspecified }
    return EnterKeyHint(rawValue: enterKeyHint(vp: vp)) ?? .unspecified
  }

  public func autoCorrectVal(vp: Int64) -> Bool? {
    guard isValid && hasAutoCorrect(vp: vp) else { return nil }
    return autoCorrect(vp: vp)
  }

  public func tabIndexVal(vp: Int64) -> Int32? {
    guard isValid && hasTabIndex(vp: vp) else { return nil }
    return tabIndex(vp: vp)
  }
}

/// `input_type` and `input_mode` -> the software keyboard to request.
///
/// Mirrors Android's `keyboardTypeForInput`: an explicit `input_mode` wins over `input_type`.
/// COLOR and FILE have no iOS text-entry equivalent and fall back to the default keyboard,
/// exactly as they fall back to `KeyboardType.Text` on Android.
///
/// DATE / TIME / DATE_TIME map to a number pad only as a last resort: the INPUT builder routes
/// DATE and DATE_TIME to the `DatePicker` widget before ever reaching a text field, so this arm
/// is reached only by bare TIME.
#if canImport(UIKit)
  func keyboardTypeForInput(
    _ kind: InputType, inputMode: InputMode = .unspecified
  ) -> UIKeyboardType {
    switch inputMode {
    case .none, .text: return .default
    case .decimal: return .decimalPad
    case .numeric: return .numberPad
    case .tel: return .phonePad
    case .search: return .webSearch
    case .email: return .emailAddress
    case .url: return .URL
    case .unspecified: break
    }
    switch kind {
    case .email: return .emailAddress
    case .number: return .decimalPad
    case .phone: return .phonePad
    case .url: return .URL
    case .search: return .webSearch
    case .date, .time, .dateTime: return .numbersAndPunctuation
    default: return .default
    }
  }
#endif

/// `enter_key_hint` and `input_type` -> the software keyboard return key label.
func submitLabelForInput(
  _ kind: InputType, enterKeyHint: EnterKeyHint = .unspecified,
  isMultiline: Bool = false
) -> SubmitLabel {
  switch enterKeyHint {
  case .enter: return .return
  case .done: return .done
  case .go: return .go
  case .next: return .next
  case .previous: return .continue
  case .search: return .search
  case .send: return .send
  case .unspecified:
    if isMultiline { return .return }
    return kind == .search ? .search : .done
  }
}

// MARK: - Design-system variant & size

extension UpbNode {
  /// `variant`; `.unspecified` when unset.
  public func variantVal(vp: Int64) -> ComponentVariant {
    guard isValid else { return .unspecified }
    return ComponentVariant(rawValue: variant(vp: vp)) ?? .unspecified
  }

  /// `size`; `.unspecified` when unset.
  public func sizeVal(vp: Int64) -> ComponentSize {
    guard isValid else { return .unspecified }
    return ComponentSize(rawValue: size(vp: vp)) ?? .unspecified
  }

  /// `icon_fill`; `.unspecified` when unset.
  public func iconFillVal(vp: Int64) -> IconFill {
    guard isValid else { return .unspecified }
    return IconFill(rawValue: iconFill(vp: vp)) ?? .unspecified
  }

  /// `progress_style`; `.linear` (a bar) when unset.
  public func progressStyleVal(vp: Int64) -> ProgressStyle {
    guard isValid else { return .linear }
    return ProgressStyle(rawValue: progressStyle(vp: vp)) ?? .linear
  }

  /// `loading_strategy`; `.unspecified` when unset.
  public func loadingStrategyVal(vp: Int64) -> LoadingStrategy {
    guard isValid else { return .unspecified }
    return LoadingStrategy(rawValue: loadingStrategy(vp: vp)) ?? .unspecified
  }

  /// `image_priority`; `false` when unset.
  public func imagePriorityVal(vp: Int64) -> Bool {
    return isValid && imagePriority(vp: vp)
  }

  /// Whether the image fetch waits for the node to approach the viewport, matching
  /// Android (`UpbTreeControls.kt`) and Web (`html.rs`).
  public func imageLoadsLazilyVal(vp: Int64) -> Bool {
    switch loadingStrategyVal(vp: vp) {
    case .eager: return false
    case .lazy: return true
    case .unspecified: return !imagePriorityVal(vp: vp)
    }
  }

  /// `image_sizes` (HTML `sizes`), or nil when empty.
  public func imageSizesStr(vp: Int64) -> String? {
    guard isValid else { return nil }
    let s = imageSizes(vp: vp)
    return s.isEmpty ? nil : s
  }
}

/// Resolves the slot width in CSS px from a `sizes` attribute, matching Android's
/// `resolveSizesToCssPx` (`UpbTreeControls.kt:350-377`).
func resolveSizesToCssPx(
  sizes: String?, measuredWidthDp: CGFloat, viewportWidthDp: CGFloat
) -> CGFloat {
  guard let sizes = sizes?.trimmingCharacters(in: .whitespacesAndNewlines), !sizes.isEmpty else {
    return measuredWidthDp
  }
  func lengthToDp(_ len: String) -> CGFloat? {
    let t = len.trimmingCharacters(in: .whitespacesAndNewlines)
    if t.hasSuffix("px"),
      let v = Double(t.dropLast(2).trimmingCharacters(in: .whitespacesAndNewlines))
    {
      return CGFloat(v)
    }
    if t.hasSuffix("vw"),
      let v = Double(t.dropLast(2).trimmingCharacters(in: .whitespacesAndNewlines))
    {
      return CGFloat(v) / 100.0 * viewportWidthDp
    }
    return nil
  }
  let condRegex = try? NSRegularExpression(pattern: "(min|max)-width\\s*:\\s*([0-9.]+)px")
  for rawEntry in sizes.split(separator: ",") {
    let e = rawEntry.trimmingCharacters(in: .whitespacesAndNewlines)
    if e.isEmpty { continue }
    if e.hasPrefix("("), let closeIdx = e.lastIndex(of: ")") {
      let cond = String(e[e.index(after: e.startIndex)..<closeIdx])
        .trimmingCharacters(in: .whitespacesAndNewlines)
      let len = String(e[e.index(after: closeIdx)...])
        .trimmingCharacters(in: .whitespacesAndNewlines)
      let nsRange = NSRange(cond.startIndex..<cond.endIndex, in: cond)
      guard let match = condRegex?.firstMatch(in: cond, options: [], range: nsRange),
        let kindRange = Range(match.range(at: 1), in: cond),
        let boundRange = Range(match.range(at: 2), in: cond),
        let bound = Double(cond[boundRange])
      else { continue }
      let kind = String(cond[kindRange])
      let matches =
        kind == "min" ? viewportWidthDp >= CGFloat(bound) : viewportWidthDp <= CGFloat(bound)
      if matches {
        return lengthToDp(len) ?? measuredWidthDp
      }
    } else {
      return lengthToDp(e) ?? measuredWidthDp
    }
  }
  return measuredWidthDp
}

/// Picks the `srcset` candidate for a slot `slotCssPx` wide at `density`, matching Android's
/// `pickSrcsetCandidateForWidth` (`UpbTreeControls.kt:384-390`).
func pickSrcsetCandidateForWidth(
  srcset: String?, slotCssPx: CGFloat, density: CGFloat
) -> String? {
  guard let srcset = srcset, !srcset.isEmpty, slotCssPx > 0 else { return nil }
  var widthCandidates: [(url: String, width: Int)] = []
  for raw in srcset.split(separator: ",") {
    let parts = raw.trimmingCharacters(in: .whitespacesAndNewlines)
      .components(separatedBy: .whitespacesAndNewlines)
      .filter { !$0.isEmpty }
    guard parts.count >= 2 else { continue }
    let u = parts[0]
    let desc = parts[1]
    if desc.hasSuffix("w"), let w = Int(desc.dropLast()) {
      widthCandidates.append((url: u, width: w))
    }
  }
  guard !widthCandidates.isEmpty else { return nil }
  let needed = slotCssPx * density
  let sorted = widthCandidates.sorted { $0.width < $1.width }
  return (sorted.first { CGFloat($0.width) >= needed } ?? sorted.last!).url
}

/// Button `size` geometry from `core/styles/aether-components.css:110-114`
/// (`.ae-button-xs` … `.ae-button-xl`): height, vertical/horizontal padding, font size.
///
/// The same numbers Android uses in `ButtonSizeSpec` (ComponentRegistry.kt:4058-4073), in points
/// rather than dp -- both platforms treat the CSS pixel as their density-independent unit.
/// `.unspecified` returns nil so the platform defaults apply, exactly as web emits no size class.
struct ButtonSizeSpec {
  let height: CGFloat
  let vertical: CGFloat
  let horizontal: CGFloat
  let fontSize: CGFloat
}

func buttonSizeSpecFor(_ size: ComponentSize) -> ButtonSizeSpec? {
  switch size {
  case .xs: return ButtonSizeSpec(height: 28, vertical: 2, horizontal: 8, fontSize: 12)
  case .sm: return ButtonSizeSpec(height: 32, vertical: 4, horizontal: 12, fontSize: 12)
  case .md: return ButtonSizeSpec(height: 40, vertical: 8, horizontal: 16, fontSize: 14)
  case .lg: return ButtonSizeSpec(height: 48, vertical: 12, horizontal: 24, fontSize: 16)
  case .xl: return ButtonSizeSpec(height: 56, vertical: 16, horizontal: 32, fontSize: 18)
  default: return nil
  }
}

// MARK: - Navigation

extension UpbNode {
  /// `target_context`; `.unspecified` when unset (same as CURRENT for a client).
  public func targetContextVal(vp: Int64) -> TargetContext {
    guard isValid else { return .unspecified }
    return TargetContext(rawValue: targetContext(vp: vp)) ?? .unspecified
  }

  /// `replaces_history_entry` (web `ae-replace="true"`, `html.rs:3032`).
  public func replacesHistoryEntryVal(vp: Int64) -> Bool {
    isValid && replacesHistoryEntry(vp: vp)
  }

  /// `download_filename`.
  ///
  /// Presence alone means "download it" (`html.rs:3017-3028`), so this returns the empty string
  /// for a bare `download` and nil only when the field is absent.
  public func downloadFilenameVal(vp: Int64) -> String? {
    guard isValid, hasDownloadFilename(vp: vp) else { return nil }
    return downloadFilename(vp: vp)
  }

  /// `prefetch_strategy`.
  ///
  /// `.unspecified` means "inherit the application default", which is HOVER (`layout.proto:332-334`).
  /// Distinct from `.none`, which disables prefetching outright.
  public func prefetchStrategyVal(vp: Int64) -> PrefetchStrategy {
    guard isValid else { return .unspecified }
    return PrefetchStrategy(rawValue: prefetchStrategy(vp: vp)) ?? .unspecified
  }

  /// `prefetchStrategyVal` with the application default (HOVER) folded in for `.unspecified`.
  public func effectivePrefetchStrategyVal(vp: Int64) -> PrefetchStrategy {
    let s = prefetchStrategyVal(vp: vp)
    return s == .unspecified ? .hover : s
  }
}

/// The declarative navigation carried by a node with a `url`: what web renders as
/// `ae-to` + `target` + `download` + `ae-prefetch` + `ae-replace` on the same element
/// (`html.rs:2728-2745` and `:3006-3034`).
///
/// The typed replacement for scraping `prefetchDefault` / `lazyTargetUrl` component props.
/// Mirrors Android's `TypedLinkNavigation` (UpbTreeControls.kt:166-183).
struct TypedLinkNavigation {
  let url: String
  let targetContext: TargetContext
  let replacesHistoryEntry: Bool
  /// Nil when absent; empty when a bare `download` was authored.
  let downloadFilename: String?
  /// Already resolved: `.unspecified` has been folded into `.hover`.
  let prefetchStrategy: PrefetchStrategy

  var opensExternally: Bool { targetContext == .new }
  var isDownload: Bool { downloadFilename != nil }
  var prefetchesInViewport: Bool { prefetchStrategy == .viewport }
  var prefetchesOnPress: Bool { prefetchStrategy == .hover }
}

/// `NodeType`s (layout.proto) whose `url` is the content they show, not a link: images, video,
/// SVG, lazy views, sub-layouts, embedded HTML, native views, the camera and canvases.
private let sourceUrlNodeTypes: Set<Int32> = [4, 14, 15, 19, 20, 21, 22, 31, 32]

/// `SemanticTag`s (layout.proto) whose `url` is a source, as web renders it (`src`, not `href`):
/// img, video, audio, iframe, picture, source, track, embed and object.
private let sourceUrlSemanticTags: Set<Int32> = [84, 85, 86, 87, 92, 93, 104, 107, 108]

extension UpbNode {
  /// Whether this node's `url` is where a tap on it goes. `url` also carries an image's or a
  /// video's source, which is no link: a tap on a logo inside a clickable row must reach the row's
  /// action, not navigate to the logo's file.
  func urlIsLink(vp: Int64) -> Bool {
    isValid && !sourceUrlNodeTypes.contains(Int32(type(vp: vp)))
      && !sourceUrlSemanticTags.contains(Int32(semanticTag(vp: vp)))
  }

  /// `TypedLinkNavigation` for this node, or nil when it carries no `url`, or its `url` is a
  /// source (`urlIsLink`).
  func linkNavigationVal(vp: Int64) -> TypedLinkNavigation? {
    guard isValid else { return nil }
    let u = url(vp: vp)
    if u.isEmpty || !urlIsLink(vp: vp) { return nil }
    // `link_relations` apply (`LinkRelations.applying`): an `external` link opens outside the
    // app. Mirrors Android `linkNavigationVal`.
    return LinkRelations.applying(
      linkRelations(vp: vp),
      to: TypedLinkNavigation(
        url: u,
        targetContext: targetContextVal(vp: vp),
        replacesHistoryEntry: replacesHistoryEntryVal(vp: vp),
        downloadFilename: downloadFilenameVal(vp: vp),
        prefetchStrategy: effectivePrefetchStrategyVal(vp: vp)
      ))
  }

  private func formatValidationBound(_ n: Double) -> String {
    return n == Double(Int64(n)) ? String(Int64(n)) : String(n)
  }

  /// Returns the default validation message for `ruleType` when `ValidationRule.error_message`
  /// is empty (or resolved from `aether.validation.*`), matching Web (`forms.ts`) and Android (`UpbTree.kt`).
  public func defaultValidationMessage(vp: Int64, ruleType: String) -> String {
    let normType = ruleType.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
    let title = nodeTitleStr(vp: vp) ?? ""
    if !title.isEmpty && (normType == "required" || normType == "pattern" || normType == "regex") {
      return title
    }
    if isValid {
      let count = validationRulesCount(vp: vp)
      for i in 0..<count {
        let rtype = validationRulesRuleType(vp: vp, i)
          .trimmingCharacters(in: .whitespacesAndNewlines)
          .lowercased()
        let matches =
          rtype == normType
          || ((normType == "pattern" || normType == "regex")
            && (rtype == "pattern" || rtype == "regex"))
          || ((normType == "cel" || normType == "custom")
            && (rtype == "cel" || rtype == "custom"))
        if matches {
          let msg = validationRulesErrorMessage(vp: vp, i)
          if !msg.isEmpty {
            return msg
          }
        }
      }
    }
    switch normType {
    case "required":
      return title.isEmpty ? "This field is required" : title
    case "pattern", "regex":
      return title.isEmpty ? "Invalid format" : title
    case "minlength":
      let minLen = isValid ? max(0, Int(minLength(vp: vp))) : 0
      return "Must be at least \(minLen) characters"
    case "maxlength":
      let maxLen = isValid ? max(0, Int(maxLength(vp: vp))) : 0
      return "Must be at most \(maxLen) characters"
    case "min":
      let minVal = minNumberVal(vp: vp).map(formatValidationBound) ?? "0"
      return "Value must be at least \(minVal)"
    case "max":
      let maxVal = maxNumberVal(vp: vp).map(formatValidationBound) ?? "0"
      return "Value must not exceed \(maxVal)"
    case "cel", "custom":
      return "Validation condition failed"
    default:
      return "Validation failed"
    }
  }

  /// Validates `text` as a candidate value for this input and returns the first failing rule's
  /// message, or `nil` when every rule passes. Mirrors Android's `UpbNode.validateInputValue`.
  public func validateInputValue(vp: Int64, text: String) -> String? {
    guard isValid else { return nil }
    let count = validationRulesCount(vp: vp)
    var checkedMinLength = false
    for i in 0..<count {
      let normalizedType = validationRulesRuleType(vp: vp, i)
        .trimmingCharacters(in: .whitespacesAndNewlines)
        .lowercased()
      let pattern = validationRulesPattern(vp: vp, i)
      let explicitMsg = validationRulesErrorMessage(vp: vp, i)
      switch normalizedType {
      case "required":
        if text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
          return explicitMsg.isEmpty
            ? defaultValidationMessage(vp: vp, ruleType: "required") : explicitMsg
        }
      case "pattern", "regex":
        if !pattern.isEmpty && !text.isEmpty {
          if let regex = try? NSRegularExpression(pattern: pattern) {
            let range = NSRange(text.startIndex..<text.endIndex, in: text)
            let match = regex.firstMatch(in: text, options: [], range: range)
            if match?.range != range {
              return explicitMsg.isEmpty
                ? defaultValidationMessage(vp: vp, ruleType: "pattern") : explicitMsg
            }
          }
        }
      case "minlength":
        checkedMinLength = true
        let minLen = Int(minLength(vp: vp))
        if minLen > 0 && !text.isEmpty && text.count < minLen {
          return explicitMsg.isEmpty
            ? defaultValidationMessage(vp: vp, ruleType: "minlength") : explicitMsg
        }
      case "maxlength":
        let maxLen = Int(maxLength(vp: vp))
        if maxLen > 0 && text.count > maxLen {
          return explicitMsg.isEmpty
            ? defaultValidationMessage(vp: vp, ruleType: "maxlength") : explicitMsg
        }
      case "min":
        if let minVal = minNumberVal(vp: vp),
          let numVal = Double(text.trimmingCharacters(in: .whitespacesAndNewlines)),
          numVal < minVal
        {
          return explicitMsg.isEmpty
            ? defaultValidationMessage(vp: vp, ruleType: "min") : explicitMsg
        }
      case "max":
        if let maxVal = maxNumberVal(vp: vp),
          let numVal = Double(text.trimmingCharacters(in: .whitespacesAndNewlines)),
          numVal > maxVal
        {
          return explicitMsg.isEmpty
            ? defaultValidationMessage(vp: vp, ruleType: "max") : explicitMsg
        }
      default:
        break
      }
    }
    if !checkedMinLength {
      let minLen = Int(minLength(vp: vp))
      if minLen > 0 && !text.isEmpty && text.count < minLen {
        return defaultValidationMessage(vp: vp, ruleType: "minlength")
      }
    }
    return nil
  }
}
