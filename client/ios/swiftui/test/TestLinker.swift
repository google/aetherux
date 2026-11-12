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

import AetherProtocol
import Foundation
import SwiftProtobuf
import aether_client_core_shared
import aether_devtools

@testable import aether_client_ios_sdk

/// Links screens the tests build by hand, the way the bundler links compiled ones.
///
/// The client styles nodes only through the linked style table: a node's inline `layoutStyle` /
/// `hoverStyle` / `activeStyle` is not a styling path. A test that assembles a `UIScreen` in code
/// passes it through [link] and mounts the result, so it exercises what production clients run.
/// Every screen is linked into one table per process, loaded into the client before `link`
/// returns; ids stay stable as it grows, so screens linked earlier in the process stay valid.
enum TestLinker {
  /// Links the serialized `UIScreen` `screen` and loads the grown table. Returns the linked screen.
  static func link(
    _ screen: Data, file: StaticString = #file, line: UInt = #line
  ) -> Data {
    guard let linked = aetherDevLink(screen: screen) else {
      fatalError("TestLinker: not a UIScreen", file: file, line: line)
    }
    guard StyleTables.load(aetherDevStyleTableBytes()) else {
      fatalError("TestLinker: the client rejected the style table", file: file, line: line)
    }
    return linked
  }

  /// [link] for a generated `UIScreen`.
  static func link(
    _ screen: Aetherux_Protocol_UIScreen, file: StaticString = #file, line: UInt = #line
  ) -> Data {
    do {
      return link(try screen.serializedData(), file: file, line: line)
    } catch {
      fatalError("TestLinker: \(error)", file: file, line: line)
    }
  }

  /// The linked twin of the route golden `compiledSuffix` (a runfiles path suffix under
  /// `compilers/jsx/testdata/golden/`, or `core/test/search_dashboard.pb`), as native clients
  /// receive it: built by `//compilers/jsx:route_goldens_native`.
  /// Loads the table all of them link into first. `nil` when the twin is not in the runfiles.
  static func goldenRoute(
    _ compiledSuffix: String, file: StaticString = #file, line: UInt = #line
  ) -> Data? {
    let native =
      compiledSuffix.hasSuffix("search_dashboard.pb")
      ? "compilers/jsx/native/search_dashboard.pb"
      : compiledSuffix
        .replacingOccurrences(
          of: "compilers/jsx/testdata/golden/", with: "compilers/jsx/native/"
        )
        .replacingOccurrences(
          of: "compilers/md/testdata/golden/", with: "compilers/jsx/native/"
        )
    guard let table = runfile("compilers/jsx/native/style_table.pb"),
      let data = runfile(native)
    else { return nil }
    if let tokens = runfile("compilers/jsx/native/tokens.ios.pb") {
      _ = TokenResolver.shared.loadBundle(tokens)
    }
    guard StyleTables.load(table) else {
      fatalError("TestLinker: the client rejected the route goldens' table", file: file, line: line)
    }
    return data
  }

  /// The runfile whose path ends with `suffix`, if any.
  private static func runfile(_ suffix: String) -> Data? {
    guard let srcDir = ProcessInfo.processInfo.environment["TEST_SRCDIR"],
      let enumerator = FileManager.default.enumerator(atPath: srcDir)
    else { return nil }
    while let element = enumerator.nextObject() as? String {
      if element.hasSuffix(suffix) {
        return try? Data(contentsOf: URL(fileURLWithPath: "\(srcDir)/\(element)"))
      }
    }
    return nil
  }

  /// [link] for a screen whose root is `root`.
  static func link(
    root: Aetherux_Protocol_UINode, file: StaticString = #file, line: UInt = #line
  ) -> Data {
    var screen = Aetherux_Protocol_UIScreen()
    screen.root = root
    return link(screen, file: file, line: line)
  }

  /// `node` linked, for a `TreePatch` that patches it in (a server links the nodes it patches in
  /// as it links whole screens).
  static func linkedNode(
    _ node: Aetherux_Protocol_UINode, file: StaticString = #file, line: UInt = #line
  ) -> Aetherux_Protocol_UINode {
    do {
      return try Aetherux_Protocol_UIScreen(
        serializedBytes: link(root: node, file: file, line: line)
      ).root
    } catch {
      fatalError("TestLinker: \(error)", file: file, line: line)
    }
  }

  /// The unlinked node a fixture's attribute map describes (`["value": "Hi", "padding": "8px"]`):
  /// node keys lowered by the core's fixture adapter (`applyPatchInstruction`, in a scratch
  /// viewport), style keys into its static `layoutStyle` by the dev tooling. No children. Pass
  /// the result through [linkedNode] before mounting it.
  static func fixtureNode(
    id: String, nodeType: Int32, attributes: [String: String],
    actions: [String: String] = [:], stateBindings: [String: String] = [:],
    file: StaticString = #file, line: UInt = #line
  ) -> Aetherux_Protocol_UINode {
    let scratch = UiViewportState()
    defer { withExtendedLifetime(scratch) {} }
    scratch.applyPatchInstruction(
      operation: 0, parentId: "", nodeId: id, nodeType: nodeType, attributes: attributes,
      actions: actions, stateBindings: stateBindings)
    guard let lowered = scratch.findNodeById(id)?.protoBytes,
      let styled = aetherDevLowerStyleAttributes(node: lowered, attributes: attributes)
    else {
      fatalError("TestLinker: could not lower fixture node \(id)", file: file, line: line)
    }
    do {
      return try Aetherux_Protocol_UINode(serializedBytes: styled)
    } catch {
      fatalError("TestLinker: \(error)", file: file, line: line)
    }
  }
}
