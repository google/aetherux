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

import CoreGraphics
import Foundation
import SwiftUI

#if canImport(UIKit)
  import UIKit
  public typealias PlatformImage = UIImage
  public typealias PlatformFont = UIFont
  public typealias PlatformFontDescriptor = UIFontDescriptor
  public typealias PlatformColor = UIColor
#elseif canImport(AppKit)
  import AppKit
  public typealias PlatformImage = NSImage
  public typealias PlatformFont = NSFont
  public typealias PlatformFontDescriptor = NSFontDescriptor
  public typealias PlatformColor = NSColor

  extension NSImage {
    /// Initializes an `NSImage` from a `CGImage` using its pixel dimensions.
    @inlinable
    public convenience init(cgImage: CGImage) {
      self.init(
        cgImage: cgImage,
        size: NSSize(width: cgImage.width, height: cgImage.height)
      )
    }

    /// Backing `CGImage` matching `UIImage.cgImage`.
    @inlinable
    public var cgImage: CGImage? {
      cgImage(forProposedRect: nil, context: nil, hints: nil)
    }

    /// Scale factor matching `UIImage.scale`.
    @inlinable
    public var scale: CGFloat { 1.0 }

    /// Encodes the image as PNG bytes, matching `UIImage.pngData()`.
    public func pngData() -> Data? {
      guard let tiff = tiffRepresentation,
        let rep = NSBitmapImageRep(data: tiff)
      else { return nil }
      return rep.representation(using: .png, properties: [:])
    }

    /// Encodes the image as JPEG bytes, matching `UIImage.jpegData(compressionQuality:)`.
    public func jpegData(compressionQuality: CGFloat) -> Data? {
      guard let tiff = tiffRepresentation,
        let rep = NSBitmapImageRep(data: tiff)
      else { return nil }
      return rep.representation(
        using: .jpeg,
        properties: [.compressionFactor: compressionQuality]
      )
    }

    /// Returns `self` on macOS (`UIImage.preparingForDisplay()` counterpart).
    @inlinable
    public func preparingForDisplay() -> NSImage? {
      self
    }
  }
#endif

extension Image {
  /// Creates a SwiftUI `Image` from a platform image (`UIImage` on iOS, `NSImage` on macOS).
  @inlinable
  public init(aetherPlatformImage: PlatformImage) {
    #if canImport(UIKit)
      self.init(uiImage: aetherPlatformImage)
    #elseif canImport(AppKit)
      self.init(nsImage: aetherPlatformImage)
    #endif
  }
}

extension PlatformColor {
  /// Primary system background color (`UIColor.systemBackground` on iOS,
  /// `NSColor.windowBackgroundColor` on macOS).
  @inlinable
  public static var aetherSystemBackground: PlatformColor {
    #if canImport(UIKit)
      return UIColor.systemBackground
    #elseif canImport(AppKit)
      return NSColor.windowBackgroundColor
    #endif
  }

  /// Secondary system background color (`UIColor.secondarySystemBackground` on iOS,
  /// `NSColor.controlBackgroundColor` on macOS).
  @inlinable
  public static var aetherSecondarySystemBackground: PlatformColor {
    #if canImport(UIKit)
      return UIColor.secondarySystemBackground
    #elseif canImport(AppKit)
      return NSColor.controlBackgroundColor
    #endif
  }

  /// Hairline separator color (`UIColor.separator` on iOS, `NSColor.separatorColor` on macOS).
  @inlinable
  public static var aetherSeparator: PlatformColor {
    #if canImport(UIKit)
      return UIColor.separator
    #elseif canImport(AppKit)
      return NSColor.separatorColor
    #endif
  }

  /// Primary text label color (`UIColor.label` on iOS, `NSColor.labelColor` on macOS).
  @inlinable
  public static var aetherLabel: PlatformColor {
    #if canImport(UIKit)
      return UIColor.label
    #elseif canImport(AppKit)
      return NSColor.labelColor
    #endif
  }
}

extension Color {
  /// SwiftUI `Color` wrapper for `PlatformColor.aetherSystemBackground`.
  @inlinable
  public static var aetherSystemBackground: Color {
    Color(PlatformColor.aetherSystemBackground)
  }

  /// SwiftUI `Color` wrapper for `PlatformColor.aetherSecondarySystemBackground`.
  @inlinable
  public static var aetherSecondarySystemBackground: Color {
    Color(PlatformColor.aetherSecondarySystemBackground)
  }

  /// SwiftUI `Color` wrapper for `PlatformColor.aetherSeparator`.
  @inlinable
  public static var aetherSeparator: Color {
    Color(PlatformColor.aetherSeparator)
  }

  /// SwiftUI `Color` wrapper for `PlatformColor.aetherLabel`.
  @inlinable
  public static var aetherLabel: Color {
    Color(PlatformColor.aetherLabel)
  }
}

extension PlatformFont {
  /// Default line height in points (`UIFont.lineHeight` on iOS, `ceil(ascender - descender + leading)` on macOS).
  @inlinable
  public var aetherLineHeight: CGFloat {
    #if canImport(UIKit)
      return lineHeight
    #elseif canImport(AppKit)
      return ceil(ascender - descender + max(0, leading))
    #endif
  }
}

/// Cross-platform system queries and actions for Aether Apple clients (iOS and macOS).
public enum PlatformShim {
  /// The canonical Aether `sys.platform` value (`"ios"` on iOS, `"macos"` on macOS).
  public static var currentName: String {
    #if os(macOS)
      return "macos"
    #else
      return "ios"
    #endif
  }

  /// The host OS version string (`UIDevice.current.systemVersion` on iOS, `major.minor.patch` on macOS).
  public static var currentOSVersion: String {
    #if canImport(UIKit)
      return UIDevice.current.systemVersion
    #else
      let v = ProcessInfo.processInfo.operatingSystemVersion
      return "\(v.majorVersion).\(v.minorVersion).\(v.patchVersion)"
    #endif
  }

  /// Backing display scale factor (`UIScreen.main.scale` on iOS, `NSScreen.main?.backingScaleFactor` on macOS).
  public static var displayScale: CGFloat {
    #if canImport(UIKit)
      return UIScreen.main.scale
    #elseif canImport(AppKit)
      return NSScreen.main?.backingScaleFactor ?? 2.0
    #else
      return 2.0
    #endif
  }

  /// Primary screen bounds in points.
  public static var mainScreenBounds: CGRect {
    #if canImport(UIKit)
      return UIScreen.main.bounds
    #elseif canImport(AppKit)
      return NSScreen.main?.frame ?? CGRect(x: 0, y: 0, width: 1280, height: 800)
    #else
      return CGRect(x: 0, y: 0, width: 1280, height: 800)
    #endif
  }

  /// Whether the user has enabled Reduce Motion in system accessibility settings.
  public static var isReduceMotionEnabled: Bool {
    #if canImport(UIKit)
      return UIAccessibility.isReduceMotionEnabled
    #elseif canImport(AppKit)
      return NSWorkspace.shared.accessibilityDisplayShouldReduceMotion
    #else
      return false
    #endif
  }

  /// Opens an external URL in the system handler (`UIApplication.shared.open` on iOS,
  /// `NSWorkspace.shared.open` on macOS).
  @MainActor @preconcurrency
  public static func openURL(_ url: URL, completion: (@Sendable (Bool) -> Void)? = nil) {
    #if canImport(UIKit)
      UIApplication.shared.open(url, options: [:], completionHandler: completion)
    #elseif canImport(AppKit)
      let ok = NSWorkspace.shared.open(url)
      completion?(ok)
    #else
      completion?(false)
    #endif
  }

  /// Posts a VoiceOver accessibility announcement.
  @MainActor @preconcurrency
  public static func postAccessibilityAnnouncement(_ payload: Any) {
    #if canImport(UIKit)
      UIAccessibility.post(notification: .announcement, argument: payload)
    #elseif canImport(AppKit)
      let text: String
      if let attr = payload as? NSAttributedString {
        text = attr.string
      } else {
        text = String(describing: payload)
      }
      NSAccessibility.post(
        element: NSApp as Any,
        notification: .announcementRequested,
        userInfo: [
          .announcement: text,
          .priority: NSAccessibilityPriorityLevel.high.rawValue,
        ]
      )
    #endif
  }
}

extension Notifications {
  /// Notification posted when the application moves to the background / resigns active.
  public static var didEnterBackground: Notification.Name {
    #if canImport(UIKit)
      return UIApplication.didEnterBackgroundNotification
    #elseif canImport(AppKit)
      return NSApplication.didResignActiveNotification
    #else
      return Notification.Name("AetherDidEnterBackground")
    #endif
  }

  /// Notification posted when the application will enter the foreground / become active.
  public static var willEnterForeground: Notification.Name {
    #if canImport(UIKit)
      return UIApplication.willEnterForegroundNotification
    #elseif canImport(AppKit)
      return NSApplication.willBecomeActiveNotification
    #else
      return Notification.Name("AetherWillEnterForeground")
    #endif
  }

  /// Notification posted when the application becomes active.
  public static var didBecomeActive: Notification.Name {
    #if canImport(UIKit)
      return UIApplication.didBecomeActiveNotification
    #elseif canImport(AppKit)
      return NSApplication.didBecomeActiveNotification
    #else
      return Notification.Name("AetherDidBecomeActive")
    #endif
  }
}
