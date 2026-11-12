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

import CoreText
import Foundation
import XCTest
import aether_client_core_shared

@testable import aether_client_ios_sdk

#if canImport(UIKit)
  import UIKit
#elseif canImport(AppKit)
  import AppKit
#endif

/// Proves the Swift `@_silgen_name` declarations actually bind to the Rust
/// `extern "C"` symbols, and that data crosses the boundary intact.
///
/// This is deliberately a separate target from `UiViewportCanvasTest`. A
/// `swift_library` only *compiles*: an unresolved `@_silgen_name` is invisible
/// until something links, so `aether_client_ios_sdk_lib` building green proves
/// nothing about symbol resolution. `ios_unit_test` does link, which makes this
/// the first build in the tree that can fail on a missing or mistyped symbol.
///
/// Keeping it isolated matters because the wider canvas test exercises the
/// legacy renderer, which is currently untrusted; a failure there would mask
/// the signal this test exists to produce.
class UpbBridgeLinkTest: XCTestCase {

  /// Loads the checked-in sample layout out of the test runfiles.
  private func loadSampleLayout() throws -> Data {
    // The linked twin native clients receive (`route_goldens_native`).
    guard let data = TestLinker.goldenRoute("core/test/search_dashboard.pb") else {
      throw XCTSkip("the linked search_dashboard.pb is not present in runfiles")
    }
    return data
  }

  /// A viewport with the sample layout applied, plus its retained pointer.
  ///
  /// The pointer comes from `getRawPointerOrZero()`, so it is owned by the
  /// `UpbTreeRef` attached to the returned `UiViewportState` and stays valid
  /// for exactly as long as that object does.
  private func makePopulatedViewport() throws -> (UiViewportState, Int64) {
    let viewportState = UiViewportState()
    let stateStore = StateStore()
    let data = try loadSampleLayout()
    try applySerializedLayout(
      bytes: data, viewportState: viewportState, stateStore: stateStore)
    return (viewportState, viewportState.getRawPointerOrZero())
  }

  /// The zero pointer must be handled without trapping.
  ///
  /// Runs first because it needs no layout: if the symbols are missing
  /// entirely, this is the cheapest possible failure.
  func testNullViewportFailsClosed() {
    let root = upbRoot(vp: 0)
    XCTAssertEqual(root.handle, -1, "null viewport should yield INVALID_NODE_HANDLE")
    XCTAssertFalse(root.resolves(vp: 0))
    XCTAssertEqual(root.childCount(vp: 0), 0)
    XCTAssertEqual(root.id(vp: 0), "", "string accessor should return empty, not crash")
    XCTAssertEqual(c_upb_viewport_retain(0), 0, "retaining a null pointer must be a no-op")
    c_upb_viewport_release(0)
  }

  /// Tree navigation symbols in `c_node_tree.rs` resolve and return real data.
  func testTreeNavigationSymbolsLink() throws {
    let (viewport, vp) = try makePopulatedViewport()
    defer { withExtendedLifetime(viewport) {} }
    XCTAssertNotEqual(vp, 0, "viewport pointer should be non-null")

    let root = upbRoot(vp: vp)
    XCTAssertNotEqual(root.handle, -1, "root handle should resolve")
    XCTAssertTrue(root.resolves(vp: vp))

    XCTAssertGreaterThan(
      c_upb_tree_node_count(vp), 0, "the parsed tree should have indexed nodes")
    XCTAssertGreaterThan(c_upb_tree_generation(vp), 0, "generation should be stamped")
    XCTAssertGreaterThan(root.childCount(vp: vp), 0, "root should have children")

    // Parent/child round trip: the ABI is passing handles, not garbage.
    let firstChild = root.child(vp: vp, index: 0)
    XCTAssertTrue(firstChild.resolves(vp: vp))
    XCTAssertEqual(firstChild.parent(vp: vp).handle, root.handle)
  }

  /// Generated field accessors in `c_node_accessors.rs` resolve.
  ///
  /// Covers one of each ABI shape, since each marshals differently and a
  /// calling-convention bug would likely hit only a subset:
  ///   * string  -> copy-out `(out_buf, buf_cap) -> needed_len`
  ///   * int32   -> plain register return
  ///   * bool    -> `u8` widened to `Bool`
  func testFieldAccessorSymbolsLink() throws {
    let (viewport, vp) = try makePopulatedViewport()
    defer { withExtendedLifetime(viewport) {} }
    let root = upbRoot(vp: vp)

    // String: exercises the copy-out convention. The sample layout's root
    // carries a known authored id.
    let rootId = root.id(vp: vp)
    XCTAssertFalse(rootId.isEmpty, "root id should be readable from arena memory")
    XCTAssertEqual(rootId, "dashboard_root")

    // The raw accessor reports the length without writing when the buffer is
    // too small, which is what lets the Swift wrapper retry on overflow.
    var tiny: [UInt8] = [0]
    let needed = tiny.withUnsafeMutableBufferPointer { buf in
      c_node_id(vp, root.handle, buf.baseAddress, 0)
    }
    XCTAssertEqual(needed, rootId.utf8.count)
    XCTAssertEqual(tiny[0], 0, "nothing may be written into an undersized buffer")

    // Enum/int32: NodeType is a plain register return.
    XCTAssertNotEqual(root.type(vp: vp), 0, "root should have a concrete NodeType")

    // Bool: Rust returns u8, Swift widens to Bool.
    _ = root.a11yHidden(vp: vp)

    // Round-trip through find-by-id, which passes a UTF-8 buffer *into* Rust.
    let found = upbFindById(vp: vp, id: "dashboard_root")
    XCTAssertEqual(found.handle, root.handle, "find_by_id should resolve the root")

    // Parameterless properties resolve the viewport from the handle's
    // generation through the retained registry.
    XCTAssertEqual(root.id, "dashboard_root")
    XCTAssertFalse(root.children.isEmpty)
  }

  /// Handles captured against one tree must fail closed against a later one.
  ///
  /// This is the generation tag working across the C ABI specifically; the
  /// Rust-side equivalent is covered by `upb_node_tree.rs` unit tests.
  func testStaleHandleFailsClosedAcrossAbi() throws {
    let (firstViewport, firstVp) = try makePopulatedViewport()
    let staleHandle = upbRoot(vp: firstVp).handle
    XCTAssertNotEqual(staleHandle, -1)

    // A second, independently parsed tree gets a fresh generation. Both
    // viewports are kept alive for the whole check so the only thing being
    // tested is the generation tag, not object lifetime.
    let (secondViewport, secondVp) = try makePopulatedViewport()
    let stale = UpbNode(handle: staleHandle)
    XCTAssertFalse(
      stale.resolves(vp: secondVp),
      "a handle from another tree's generation must not resolve")
    XCTAssertTrue(stale.resolves(vp: firstVp))

    withExtendedLifetime(firstViewport) {}
    withExtendedLifetime(secondViewport) {}
  }

  /// A retained pointer keeps the Rust viewport alive while Swift holds the
  /// owner, and a handle whose owner is gone resolves to nothing instead of
  /// dereferencing freed memory.
  func testRetainedPointerOutlivesReadsAndFailsClosedAfterRelease() throws {
    var viewport: UiViewportState? = UiViewportState()
    let stateStore = StateStore()
    try applySerializedLayout(
      bytes: try loadSampleLayout(), viewportState: viewport!, stateStore: stateStore)

    // Observe the owner weakly: holding it strongly would, by contract, keep
    // the pointer valid regardless of what happens to the viewport object.
    weak var owner: UpbTreeRef? = viewport?.upbTreeRef
    XCTAssertNotNil(owner, "a viewport should have a retained owner")
    XCTAssertTrue(viewport?.upbTreeRef === owner, "one owner per viewport object")
    let vp = try XCTUnwrap(viewport?.getRawPointerOrZero())
    XCTAssertEqual(vp, owner?.vp)

    let root = upbRoot(vp: vp)
    XCTAssertEqual(root.id, "dashboard_root")

    // Dropping the Swift object releases the owner. Every read through the
    // handle now fails closed.
    viewport = nil
    XCTAssertNil(owner, "the owner must die with the viewport object")
    XCTAssertEqual(resolveViewportPtr(handle: root.handle), 0)
    XCTAssertEqual(root.id, "")
    XCTAssertTrue(root.children.isEmpty)
    XCTAssertTrue(root.protoBytes.isEmpty)
  }

  /// A handle the core mints after a layout swap resolves before any Swift mint
  /// site (`upbRoot` / `upbFindById`) has registered the new generation.
  ///
  /// `getRawPointerOrZero()` is one associated-object read on the render hot
  /// path and registers nothing; the mint sites register, and `resolveTreeRef`
  /// heals a miss against the viewport registered last. A host reading
  /// `c_upb_tree_root` straight over the C ABI relies on that healing path.
  func testCoreMintedHandleResolvesAfterLayoutSwap() throws {
    let (viewport, vp) = try makePopulatedViewport()
    defer { withExtendedLifetime(viewport) {} }
    let firstGeneration = c_upb_tree_generation(vp)
    // The Swift mint site registers the first generation.
    XCTAssertEqual(upbRoot(vp: vp).id, "dashboard_root")

    // Re-applying a layout re-indexes the tree under a fresh generation that no
    // Swift mint site has seen.
    try applySerializedLayout(
      bytes: try loadSampleLayout(), viewportState: viewport, stateStore: StateStore())
    let secondGeneration = c_upb_tree_generation(vp)
    XCTAssertNotEqual(secondGeneration, firstGeneration, "a swap must re-stamp the tree")
    let coreMinted = UpbNode(handle: c_upb_tree_root(vp))
    XCTAssertNotEqual(coreMinted.handle, -1)
    XCTAssertEqual(
      UInt32(truncatingIfNeeded: UInt64(bitPattern: coreMinted.handle) >> 32),
      UInt32(bitPattern: secondGeneration),
      "the handle must carry the new generation")

    // Parameterless reads resolve the viewport from the handle alone.
    XCTAssertEqual(resolveViewportPtr(handle: coreMinted.handle), vp)
    XCTAssertEqual(coreMinted.id, "dashboard_root")
    XCTAssertFalse(coreMinted.children.isEmpty)
  }

  /// Verifies that the zero-copy C-ABI symbols `c_entity_arena_put_proto` and
  /// `c_entity_arena_apply_delta_proto` link and ingest binary Protobuf wire bytes.
  func testEntityArenaBinaryProtoSymbolsLinkAndIngest() {
    let sampleProto = Data([
      0x08, 0x65, 0x12, 0x09, 0x6D, 0x65, 0x64, 0x69, 0x61, 0x3A, 0x31, 0x30, 0x31,
    ])
    let putResult = upbEntityArenaPutProto(key: "media:101", data: sampleProto)
    XCTAssertTrue(putResult, "upbEntityArenaPutProto should succeed over C-ABI")

    // A bridged NSString key has no contiguous UTF-8 storage up front; the
    // wrapper must still deliver it.
    let bridgedKey = NSString(string: "media:").appending("102")
    XCTAssertTrue(upbEntityArenaPutProto(key: bridgedKey, data: sampleProto))
  }

  /// `c_upb_tree_revision` returns the full `i64`, and `c_upb_tree_edge_kinds` resolves and fails
  /// closed on a null viewport or stale handle.
  func testRevisionAndEdgeKindsSymbolsLink() throws {
    let (viewport, vp) = try makePopulatedViewport()
    defer { withExtendedLifetime(viewport) {} }
    XCTAssertEqual(c_upb_tree_revision(vp), 0, "a freshly loaded generation is revision 0")
    XCTAssertEqual(c_upb_tree_revision(0), 0)
    XCTAssertEqual(c_upb_tree_edge_kinds(0, upbRoot(vp: vp).handle), 0)
    XCTAssertEqual(c_upb_tree_edge_kinds(vp, -1), 0)

    // Every word stays inside its 18 packed slots (padding, margin, size). The per-arm decoding
    // is covered against a synthetic tree in `RenderFastPathTest`.
    var stack = [upbRoot(vp: vp)]
    var visited = 0
    while let node = stack.popLast() {
      visited += 1
      XCTAssertEqual(node.edgeKinds(vp: vp) >> 54, 0, node.id(vp: vp))
      for i in 0..<node.childCount(vp: vp) { stack.append(node.child(vp: vp, index: i)) }
    }
    XCTAssertGreaterThan(visited, 1)
  }

  /// `c_upb_trim_memory` reaches `aether_core_trim_memory`, which counts every call.
  func testTrimMemorySymbolsLink() {
    let before = c_upb_trim_events_total()
    // Level 0 is not a trim level: it is counted and otherwise does nothing.
    c_upb_trim_memory(0)
    XCTAssertEqual(c_upb_trim_events_total(), before + 1)
  }

  /// The batched changed-keys, archetype, item-topology and edit-stamp symbols link and fail
  /// closed on a null viewport, a null buffer or an invalid handle.
  func testPrefetchAndUpdateSymbolsLink() throws {
    let (viewport, vp) = try makePopulatedViewport()
    defer { withExtendedLifetime(viewport) {} }
    var keys = Array("a".utf8) + [0] + Array("b".utf8)
    XCTAssertEqual(
      keys.withUnsafeMutableBufferPointer {
        c_upb_viewport_apply_changed_keys(0, $0.baseAddress, $0.count, nil, 0)
      }, -1)
    XCTAssertEqual(c_upb_viewport_apply_changed_keys(vp, nil, 0, nil, 0), -1)

    let enabled = c_upb_template_archetypes_enabled()
    defer { c_upb_set_template_archetypes_enabled(enabled) }
    c_upb_set_template_archetypes_enabled(0)
    XCTAssertEqual(c_upb_template_archetypes_enabled(), 0)
    c_upb_set_template_archetypes_enabled(1)
    XCTAssertEqual(c_upb_template_archetypes_enabled(), 1)
    c_upb_clear_template_archetype_cache()

    let root = upbRoot(vp: vp)
    var handles: [Int64] = [root.handle, -1]
    var hashes = [UInt64](repeating: 7, count: 2)
    var counts = [UInt32](repeating: 7, count: 2)
    let written = handles.withUnsafeMutableBufferPointer { h in
      hashes.withUnsafeMutableBufferPointer { out in
        counts.withUnsafeMutableBufferPointer { c in
          c_upb_tree_item_topologies(vp, h.baseAddress, h.count, out.baseAddress, c.baseAddress)
        }
      }
    }
    XCTAssertEqual(written, 2)
    XCTAssertNotEqual(hashes[0], 0)
    XCTAssertGreaterThan(counts[0], 1, "the root's subtree counts every node")
    XCTAssertEqual(hashes[1], 0, "an invalid handle has no topology")
    XCTAssertEqual(counts[1], 0)
    XCTAssertEqual(c_upb_tree_item_topologies(0, nil, 0, nil, nil), 0)

    XCTAssertEqual(c_upb_tree_node_edit_stamp(vp, root.handle), 0, "an unpatched node")
    XCTAssertEqual(c_upb_tree_node_edit_stamp(0, root.handle), 0)
    XCTAssertEqual(c_upb_tree_node_edit_stamp(vp, -1), 0)
  }

  /// A viewport whose root holds `rows` text nodes `row_<i>`, row `i` bound to
  /// `keys[i % keys.count]`, built through the UniFFI patch adapter (no layout proto needed).
  private func makeBoundRowsViewport(rows: Int, keys: [String]) -> (UiViewportState, StateStore) {
    let viewportState = UiViewportState()
    let stateStore = StateStore()
    for key in keys { stateStore.setState(key: key, value: "0") }
    viewportState.setStateStore(stateStore: stateStore)
    viewportState.applyPatchInstruction(
      operation: 0, parentId: "", nodeId: "rows_root", nodeType: 1, attributes: [:],
      actions: [:], stateBindings: [:])
    for i in 0..<rows {
      viewportState.applyPatchInstruction(
        operation: 0, parentId: "rows_root", nodeId: "row_\(i)", nodeType: 2,
        attributes: ["value": "0"], actions: [:],
        stateBindings: ["value": keys[i % keys.count]])
    }
    return (viewportState, stateStore)
  }

  /// More changed handles than `applyChangedKeysFast`'s 64-slot inline buffer, for one key and
  /// for a batch: every handle comes back through the core's overflow stash
  /// (`c_upb_viewport_take_changed_handles`), each exactly once.
  func testApplyChangedKeysFastReturnsEveryHandlePastTheInlineBuffer() throws {
    let savedFlag = PerfFlags.optimizedUpdates
    defer { PerfFlags.optimizedUpdates = savedFlag }
    PerfFlags.optimizedUpdates = true
    let rows = 100
    let expected = Set((0..<rows).map { "row_\($0)" })

    let (single, singleStore) = makeBoundRowsViewport(rows: rows, keys: ["shared"])
    defer { withExtendedLifetime(single) {} }
    XCTAssertNotEqual(single.getRawPointerOrZero(), 0)
    singleStore.setState(key: "shared", value: "1")
    var changed = single.applyChangedKeysFast(["shared"])
    XCTAssertEqual(changed.count, rows)
    XCTAssertEqual(Set(changed).count, rows, "no handle is reported twice")
    XCTAssertEqual(Set(single.nodeIds(forHandles: changed)), expected)
    XCTAssertEqual(
      upbFindById(vp: single.getRawPointerOrZero(), id: "row_99").textValueStr(
        vp: single.getRawPointerOrZero()), "1")

    // The stash is drained: an unchanged value reports nothing and leaves nothing behind.
    XCTAssertEqual(single.applyChangedKeysFast(["shared"]), [])
    var leftover = [Int64](repeating: 0, count: 4)
    XCTAssertEqual(
      leftover.withUnsafeMutableBufferPointer {
        c_upb_viewport_take_changed_handles($0.baseAddress, $0.count)
      }, 0)

    let (batched, batchedStore) = makeBoundRowsViewport(rows: rows, keys: ["even", "odd"])
    defer { withExtendedLifetime(batched) {} }
    batchedStore.setState(key: "even", value: "1")
    batchedStore.setState(key: "odd", value: "1")
    changed = batched.applyChangedKeysFast(["even", "odd"])
    XCTAssertEqual(changed.count, rows)
    XCTAssertEqual(Set(changed).count, rows)
    XCTAssertEqual(Set(batched.nodeIds(forHandles: changed)), expected)
  }

  /// Keys the C ABI cannot carry fall back to the UniFFI path instead of failing: a batch with an
  /// embedded NUL (the C separator) and an empty key still reconcile the other keys, and a key
  /// lossily decoded from invalid UTF-8 is valid Swift UTF-8 that matches nothing.
  func testApplyChangedKeysFastFallsBackForKeysTheCAbiCannotCarry() throws {
    let savedFlag = PerfFlags.optimizedUpdates
    defer { PerfFlags.optimizedUpdates = savedFlag }
    PerfFlags.optimizedUpdates = true
    let (viewport, store) = makeBoundRowsViewport(rows: 4, keys: ["a", "b"])
    defer { withExtendedLifetime(viewport) {} }

    store.setState(key: "a", value: "1")
    var changed = viewport.applyChangedKeysFast(["a", "x\u{0}y"])
    XCTAssertEqual(Set(viewport.nodeIds(forHandles: changed)), ["row_0", "row_2"])

    store.setState(key: "b", value: "1")
    changed = viewport.applyChangedKeysFast(["", "b"])
    XCTAssertEqual(Set(viewport.nodeIds(forHandles: changed)), ["row_1", "row_3"])

    // A single key goes to `c_upb_viewport_apply_changed_key` as-is; one with a NUL or an empty
    // one matches no binding.
    XCTAssertEqual(viewport.applyChangedKeysFast(["a\u{0}"]), [])
    XCTAssertEqual(viewport.applyChangedKeysFast([""]), [])
    let lossy = String(decoding: [0x61, 0xFF, 0xFE] as [UInt8], as: UTF8.self)
    XCTAssertEqual(viewport.applyChangedKeysFast([lossy]), [])
    XCTAssertEqual(viewport.applyChangedKeysFast([lossy, "a"]), [])

    // Invalid UTF-8 straight through the C ABI is declined, not trapped.
    var invalid: [UInt8] = [0x61, 0, 0xFF]
    let vp = viewport.getRawPointerOrZero()
    XCTAssertEqual(
      invalid.withUnsafeMutableBufferPointer {
        c_upb_viewport_apply_changed_keys(vp, $0.baseAddress, $0.count, nil, 0)
      }, -1)
    XCTAssertEqual(
      invalid.withUnsafeMutableBufferPointer {
        c_upb_viewport_apply_changed_key(vp, $0.baseAddress! + 2, 1, nil, 0)
      }, -1)
  }

  /// All 26 FastText and FlatScene C-ABI symbols link, resolve CoreText fonts, measure/shape
  /// text, and build/diff/release a `FlatScene` over the C bridge.
  func testFastTextAndFlatSceneSymbolsLink() throws {
    defer {
      c_upb_set_fast_text_solve_context(0, 1.0, 1.0, 0)
      _ = c_upb_set_fast_text_font_fallback(1, nil, 0)
      c_upb_set_fast_text_glyph_advance_mode(0)
    }

    let (viewport, _) = makeBoundRowsViewport(rows: 1, keys: ["k"])
    defer { withExtendedLifetime(viewport) {} }
    let vp = viewport.getRawPointerOrZero()
    XCTAssertNotEqual(vp, 0)
    let root = upbRoot(vp: vp)
    let row0 = upbFindById(vp: vp, id: "row_0")
    XCTAssertTrue(row0.isValid)

    // Resolve the system UI font path and PostScript name via CoreText and register slot 0.
    let uiFont = PlatformFont.systemFont(ofSize: 16.0, weight: .regular)
    let ctFont = uiFont as CTFont
    let desc = CTFontCopyFontDescriptor(ctFont)
    if let url = CTFontDescriptorCopyAttribute(desc, kCTFontURLAttribute) as? URL,
      let psName = CTFontCopyPostScriptName(ctFont) as String?
    {
      let pathBytes = Array(url.path.utf8)
      let psBytes = Array(psName.utf8)
      let ttcIdx = pathBytes.withUnsafeBufferPointer { p in
        psBytes.withUnsafeBufferPointer { ps in
          c_upb_resolve_ttc_index(p.baseAddress, p.count, ps.baseAddress, ps.count)
        }
      }
      XCTAssertGreaterThanOrEqual(ttcIdx, 0)
      let fontId = pathBytes.withUnsafeBufferPointer { p in
        c_upb_register_fast_text_font(p.baseAddress, p.count, ttcIdx, 1, 400, 0, 0)
      }
      XCTAssertGreaterThanOrEqual(fontId, 0)

      var fileBuf = [UInt8](repeating: 0, count: 512)
      let fileLen = fileBuf.withUnsafeMutableBufferPointer { b in
        c_upb_fast_text_font_file(fontId, b.baseAddress, Int32(b.count))
      }
      XCTAssertGreaterThan(fileLen, 0)

      let localeBytes = Array("en-US".utf8)
      let fbActive = localeBytes.withUnsafeBufferPointer { l in
        c_upb_set_fast_text_font_fallback(1, l.baseAddress, l.count)
      }
      XCTAssertEqual(fbActive, 1)
      c_upb_set_fast_text_glyph_advance_mode(2)
      c_upb_set_fast_text_solve_context(vp, 2.0, 1.0, 1)

      let packedMeasure = c_upb_measure_fast_text(
        vp, row0.handle, Int64(bitPattern: row0.typoLo(vp: vp)),
        Int64(bitPattern: row0.typoHi(vp: vp)), Int32.max, Float.nan, 0, 640, 2.0, 1.0, 0)
      XCTAssertGreaterThanOrEqual(packedMeasure, 0)

      var runsBuf = [Int32](repeating: 0, count: 64)
      var glyphsBuf = [Int32](repeating: 0, count: 64)
      var posBuf = [Float](repeating: 0, count: 128)
      let counts = runsBuf.withUnsafeMutableBufferPointer { r in
        glyphsBuf.withUnsafeMutableBufferPointer { g in
          posBuf.withUnsafeMutableBufferPointer { pos in
            c_upb_fetch_fast_text_glyphs(
              vp, row0.handle, r.baseAddress, Int32(r.count), g.baseAddress, Int32(g.count),
              pos.baseAddress, Int32(pos.count))
          }
        }
      }
      XCTAssertGreaterThan(counts, 0)
      let hit = c_upb_fast_text_hit_test(vp, row0.handle, 1.0, 1.0)
      XCTAssertEqual(hit, -1)

      let textBytes = Array("Hello العالم".utf8)
      var bidiOut = [UInt8](repeating: 0, count: 32)
      let bidiLen = textBytes.withUnsafeBufferPointer { t in
        bidiOut.withUnsafeMutableBufferPointer { b in
          c_upb_fast_text_bidi_levels(t.baseAddress, t.count, 0, b.baseAddress, Int32(b.count))
        }
      }
      XCTAssertGreaterThan(bidiLen, 0)
    }

    // Exercise the 16 FlatScene C-ABI symbols against our minimal Box -> Text viewport.
    let sceneHandle = c_upb_build_flat_scene(vp, root.handle, 640, 2.0, 1.0, 0, 0, 1, -1)
    _ = c_upb_flat_scene_last_fallback()
    if sceneHandle != 0 {
      XCTAssertGreaterThan(c_upb_flat_scene_width_px(sceneHandle), 0)
      XCTAssertGreaterThanOrEqual(c_upb_flat_scene_height_px(sceneHandle), 0)
      let opsLen = c_upb_flat_scene_array_length(sceneHandle, 0)
      XCTAssertGreaterThan(opsLen, 0)
      var ops = [Int32](repeating: 0, count: Int(opsLen))
      let copiedOps = ops.withUnsafeMutableBufferPointer {
        c_upb_flat_scene_copy_ints(sceneHandle, 0, $0.baseAddress, Int32($0.count))
      }
      XCTAssertEqual(copiedOps, opsLen)

      let fLen = c_upb_flat_scene_array_length(sceneHandle, 3)
      var floats = [Float](repeating: 0, count: max(1, Int(fLen)))
      _ = floats.withUnsafeMutableBufferPointer {
        c_upb_flat_scene_copy_floats(sceneHandle, $0.baseAddress, Int32($0.count))
      }
      _ = c_upb_flat_scene_string_hash(sceneHandle, 0)
      var sLen = 0
      _ = c_upb_flat_scene_string_slice(sceneHandle, 0, &sLen)

      var meta4 = [Int64](repeating: 0, count: 4)
      let sceneHandle2 = meta4.withUnsafeMutableBufferPointer { m in
        c_upb_build_and_diff_flat_scene(
          vp, root.handle, 640, 2.0, 1.0, 0, 0, 1, -1, 0, m.baseAddress)
      }
      if sceneHandle2 != 0 {
        _ = c_upb_flat_scene_diff_mask(sceneHandle, sceneHandle2)
        _ = c_upb_flat_scene_changed_strings_mask(sceneHandle, sceneHandle2)
        // `c_upb_diff_and_swap_flat_scene` frees `prevPtr` (`sceneHandle`), leaving `sceneHandle2`
        // alive to be released by `c_upb_release_flat_scene`.
        _ = meta4.withUnsafeMutableBufferPointer { m in
          c_upb_diff_and_swap_flat_scene(sceneHandle, sceneHandle2, m.baseAddress)
        }
        c_upb_release_flat_scene(sceneHandle2)
      } else {
        c_upb_release_flat_scene(sceneHandle)
      }
    }

    var handles: [Int64] = [root.handle]
    let builtCount = handles.withUnsafeBufferPointer { h in
      c_upb_prefetch_flat_scenes(vp, h.baseAddress, Int32(h.count), 640, 2.0, 1.0, 0, 0, 1)
    }
    XCTAssertGreaterThanOrEqual(builtCount, 0)
    _ = c_upb_get_flat_downgraded(vp, root.handle)

    var outHandles = [Int64](repeating: 0, count: 4)
    let patchCount = outHandles.withUnsafeMutableBufferPointer { out in
      c_upb_viewport_apply_tree_patches(vp, nil, 0, out.baseAddress, out.count)
    }
    XCTAssertEqual(patchCount, -1)
  }
}
