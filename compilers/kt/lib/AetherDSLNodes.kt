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

@file:Suppress("WildcardImport", "PackageName", "UNUSED_PARAMETER", "UNUSED_VARIABLE")

package com.google.aetherux.dsl

import com.google.aetherux.protocol.*

// `AetherNode` and the node classes the composables build.

// =========================================================================
// AETHER NODE BASE & PROFILING
// =========================================================================

/**
 * Base of the authoring node tree.
 *
 * This library is the *typing surface* for Kotlin layouts: it lets a layout file compile and gives
 * IDEs completion. It does **not** emit protos. The only emitter is `AetherFirExtractor`
 * (compilers/kt/src), which lowers the source PSI directly; the node/modifier state collected here
 * is never read on the wire path. A field that must reach a client therefore needs a writer in the
 * extractor, not here.
 */
open class AetherNode(val type: String) {
  internal val attributes = mutableMapOf<String, Any>()
  internal val htmlPassthrough = mutableMapOf<String, Any>()
  internal val componentProps = mutableMapOf<String, Any>()
  internal val styleProperties = mutableMapOf<String, Any>()
  internal val actions = mutableMapOf<String, AetherAction>()
  internal val stateBindings = mutableMapOf<String, AetherExpression>()
  val children = mutableListOf<AetherNode>()
  var parent: AetherNode? = null
  val nodeValidationRules = mutableListOf<com.google.aetherux.protocol.ValidationRule>()
  val classes = mutableListOf<String>()
  var semanticTag: SemanticTag = SemanticTag.SEMANTIC_TAG_UNSPECIFIED
  var testId: String? = null

  // Typed node state. These are serialized to typed proto fields rather than
  // into the untyped property map.
  internal val selectOptions = mutableListOf<com.google.aetherux.protocol.SelectOption>()
  internal var scrollVirtualized: Boolean? = null
  internal var scrollItemHeight: Int = 0
  internal var scrollOverscanCount: Int = 0
  internal var filterQueryStateKey: String = ""
  internal val filterMatchFields = mutableListOf<String>()
  internal var languageTag: String = ""
  internal var tableCell: com.google.aetherux.protocol.TableCellInfo? = null

  fun addChild(child: AetherNode) {
    child.parent = this
    children.add(child)
  }

  fun applyModifier(modifier: Modifier) {
    for ((k, v) in modifier.styles) {
      if (k == "padding") {
        val pStr = v.toString()
        val pNum = pStr.removeSuffix("px").toIntOrNull()
        if (pNum != null) {
          styleProperties["paddingTop"] = pNum
          styleProperties["paddingRight"] = pNum
          styleProperties["paddingBottom"] = pNum
          styleProperties["paddingLeft"] = pNum
        } else {
          styleProperties["padding"] = pStr
        }
      } else if (k == "paddingHorizontal") {
        val pNum = v.toString().removeSuffix("px").toIntOrNull()
        if (pNum != null) {
          styleProperties["paddingStart"] = pNum
          styleProperties["paddingEnd"] = pNum
        } else {
          styleProperties["paddingHorizontal"] = v.toString()
        }
      } else if (k == "paddingVertical") {
        val pNum = v.toString().removeSuffix("px").toIntOrNull()
        if (pNum != null) {
          styleProperties["paddingTop"] = pNum
          styleProperties["paddingBottom"] = pNum
        } else {
          styleProperties["paddingVertical"] = v.toString()
        }
      } else if (k.startsWith("action:")) {
        val actionName = k.removePrefix("action:")
        if (v is AetherAction) {
          actions[actionName] = v
        }
      } else if (
        k == "testId" ||
          k == "attr:testId" ||
          k == "attr:data-testid" ||
          k == "attr:data-test" ||
          k == "attr:testID"
      ) {
        this.testId = v.toString()
      } else if (k.startsWith("attr:")) {
        val attrKey = k.removePrefix("attr:")
        if (
          attrKey == "data-testid" ||
            attrKey == "data-test" ||
            attrKey == "testID" ||
            attrKey == "testId"
        ) {
          this.testId = v.toString()
        } else {
          attributes[attrKey] = v
        }
      } else if (k == "className") {
        val names = v.toString().split(" ").filter { it.isNotBlank() }
        classes.addAll(names)
      } else if (k == "semanticTag" && v is SemanticTag) {
        this.semanticTag = v
      } else {
        styleProperties[k] = v
      }
    }
  }
}

// =========================================================================
// NODE HIERARCHY
// =========================================================================

open class ColumnNode(modifier: Modifier = Modifier()) : AetherNode("Column"), ColumnScope {
  init {
    attributes["direction"] = "vertical"
    applyModifier(modifier)
  }

  override fun Modifier.align(alignment: Alignment.Horizontal): Modifier =
    this.withStyle("alignSelf", alignment.value)
}

open class RowNode(modifier: Modifier = Modifier()) : AetherNode("Row"), RowScope {
  init {
    attributes["direction"] = "horizontal"
    applyModifier(modifier)
  }

  override fun Modifier.align(alignment: Alignment.Vertical): Modifier =
    this.withStyle("alignSelf", alignment.value)
}

open class BoxNode(modifier: Modifier = Modifier()) : AetherNode("Box"), BoxScope {
  init {
    applyModifier(modifier)
  }

  override fun Modifier.align(alignment: Alignment): Modifier =
    this.withStyle("alignSelf", alignment.value)
}

open class TextNode(
  val textExpr: AetherExpression,
  modifier: Modifier = Modifier(),
  color: Color? = null,
  fontSize: SpValue? = null,
  fontWeight: String? = null,
  val style: TextStyle? = null,
  val maxLines: String? = null,
) : AetherNode("Text") {
  constructor(
    text: Any,
    modifier: Modifier = Modifier(),
    color: Color? = null,
    fontSize: SpValue? = null,
    fontWeight: String? = null,
    style: TextStyle? = null,
    maxLines: String? = null,
  ) : this(
    if (text is AetherExpression) text else Literal(text.toString()),
    modifier,
    color,
    fontSize,
    fontWeight,
    style,
    maxLines,
  )

  init {
    applyModifier(modifier)
    if (textExpr.isDynamic) {
      stateBindings["value"] = textExpr
    } else {
      attributes["value"] = stripQuotes(textExpr.serializeForLegacy())
    }
    val effectiveColor = color ?: style?.color
    if (effectiveColor != null) {
      styleProperties["color"] = effectiveColor.toString()
    }
    val effectiveFontSize = fontSize ?: style?.fontSize
    if (effectiveFontSize != null) styleProperties["fontSize"] = effectiveFontSize.value.toInt()
    val effectiveFontWeight = fontWeight ?: style?.fontWeight
    if (effectiveFontWeight != null) styleProperties["fontWeight"] = effectiveFontWeight
    if (maxLines != null) attributes["maxLines"] = maxLines
  }
}

open class ButtonNode(
  variant: ComponentVariant = ComponentVariant.Unspecified,
  size: ComponentSize = ComponentSize.Unspecified,
  onClick: AetherAction? = null,
  modifier: Modifier = Modifier(),
  buttonType: String? = null,
  val disabled: Boolean = false,
) : AetherNode("Button") {
  init {
    attributes["variant"] = variant.name.lowercase()
    attributes["size"] = size.name.lowercase()
    if (buttonType != null) attributes["buttonType"] = buttonType
    if (disabled) attributes["disabled"] = "true"
    applyModifier(modifier)
    if (onClick != null) actions["onClick"] = onClick
  }
}

open class SpacerNode(
  val widthDp: DpValue? = null,
  val heightDp: DpValue? = null,
  modifier: Modifier = Modifier(),
) : AetherNode("Spacer") {
  init {
    if (widthDp != null) attributes["width"] = widthDp.toString()
    if (heightDp != null) attributes["height"] = heightDp.toString()
    applyModifier(modifier)
  }
}

enum class ContentScale(val value: String) {
  Crop("cover"),
  Fit("contain"),
  FillBounds("fill"),
  Inside("scale-down"),
  None("none"),
}

open class ImageNode(
  val srcExpr: AetherExpression,
  val alt: String = "",
  val widthDp: DpValue? = null,
  val heightDp: DpValue? = null,
  modifier: Modifier = Modifier(),
  val contentScale: ContentScale? = null,
  val zoomable: Boolean = false,
  val gallery: String? = null,
) : AetherNode("Image") {
  constructor(
    src: Any = "",
    alt: String = "",
    widthDp: DpValue? = null,
    heightDp: DpValue? = null,
    modifier: Modifier = Modifier(),
    contentScale: ContentScale? = null,
    zoomable: Boolean = false,
    gallery: String? = null,
  ) : this(
    if (src is AetherExpression) src else Literal(src.toString()),
    alt,
    widthDp,
    heightDp,
    modifier,
    contentScale,
    zoomable,
    gallery,
  )

  init {
    attributes["alt"] = alt
    if (widthDp != null) attributes["width"] = widthDp.toString()
    if (heightDp != null) attributes["height"] = heightDp.toString()
    if (contentScale != null) attributes["contentMode"] = contentScale.value
    if (zoomable) attributes["zoomable"] = "true"
    if (gallery != null) attributes["gallery"] = gallery
    if (srcExpr.isDynamic) {
      stateBindings["src"] = srcExpr
    } else {
      attributes["src"] = stripQuotes(srcExpr.serializeForLegacy())
    }
    applyModifier(modifier)
  }
}

open class ScrollViewNode(
  val virtual: Boolean? = null,
  val itemHeight: Int? = null,
  val overscan: Int? = null,
  modifier: Modifier = Modifier(),
  val onEndReached: AetherAction? = null,
  val endReachedThreshold: Float? = null,
  val isLoadingKey: String = "",
) : AetherNode("ScrollView") {
  init {
    scrollVirtualized = virtual
    if (itemHeight != null) scrollItemHeight = itemHeight
    if (overscan != null) scrollOverscanCount = overscan
    if (onEndReached != null) actions["onEndReached"] = onEndReached
    if (endReachedThreshold != null) attributes["endReachedThreshold"] = endReachedThreshold
    if (isLoadingKey.isNotEmpty()) attributes["isLoadingKey"] = isLoadingKey
    applyModifier(modifier)
  }
}

open class FormNode(modifier: Modifier = Modifier(), val onSubmitAction: AetherAction? = null) :
  AetherNode("Form") {
  init {
    attributes["semantic_tag"] = "form"
    attributes["a11y_role"] = "form"
    applyModifier(modifier)
    if (onSubmitAction != null) {
      actions["onSubmit"] = onSubmitAction
    }
  }
}

open class SuspenseNode(modifier: Modifier = Modifier()) : AetherNode("Suspense") {
  init {
    applyModifier(modifier)
  }
}

open class ErrorBoundaryNode(modifier: Modifier = Modifier()) : AetherNode("ErrorBoundary") {
  init {
    applyModifier(modifier)
  }
}

open class CameraViewNode(val facing: String = "back", modifier: Modifier = Modifier()) :
  AetherNode("CameraView") {
  init {
    attributes["facing"] = facing
    applyModifier(modifier)
  }
}

open class NativeViewNode(val viewType: String, modifier: Modifier = Modifier()) :
  AetherNode("NativeView") {
  init {
    attributes["viewType"] = viewType
    applyModifier(modifier)
  }
}

open class FoldNode(modifier: Modifier = Modifier()) : AetherNode("Fold") {
  init {
    applyModifier(modifier)
  }
}

open class SubtreeTemplateNode(val templateId: String, modifier: Modifier = Modifier()) :
  AetherNode("SubtreeTemplate") {
  init {
    attributes["templateId"] = templateId
    applyModifier(modifier)
  }
}

data class ValidationRuleSpec(val ruleType: String, val message: String = "")

fun required(msg: String = ""): ValidationRuleSpec = ValidationRuleSpec("required", msg)

fun pattern(regex: String, msg: String = ""): ValidationRuleSpec =
  ValidationRuleSpec("pattern", msg)

fun validationRules(vararg rules: ValidationRuleSpec): List<ValidationRuleSpec> = rules.toList()

open class InputNode(
  val placeholder: String = "",
  val stateKey: String = "",
  val valueExpr: AetherExpression? = null,
  val syncTriggerExpr: AetherExpression? = null,
  val multiline: Boolean = false,
  val rules: List<ValidationRuleSpec>? = null,
  modifier: Modifier = Modifier(),
  val pattern: String? = null,
  val title: String? = null,
  val required: Boolean = false,
  val onValueChange: ((Any) -> Unit)? = null,
) : AetherNode("Input") {
  init {
    val resolvedStateKey =
      if (stateKey.isNotEmpty()) {
        stateKey
      } else {
        when (valueExpr) {
          is StateVariable -> valueExpr.key
          is BinaryOp -> (valueExpr.left as? StateVariable)?.key ?: ""
          else -> ""
        }
      }
    attributes["placeholder"] = placeholder
    if (resolvedStateKey.isNotEmpty()) {
      attributes["stateKey"] = resolvedStateKey
    }
    if (pattern != null) attributes["pattern"] = pattern
    if (title != null) attributes["title"] = title
    if (required) attributes["required"] = "true"
    if (multiline) attributes["multiline"] = true

    if (rules != null && rules.isNotEmpty()) {
      for (r in rules) {
        val ruleProto =
          com.google.aetherux.protocol.ValidationRule.newBuilder()
            .setRuleType(r.ruleType)
            .apply { if (r.message.isNotEmpty()) setErrorMessage(r.message) }
            .build()
        nodeValidationRules.add(ruleProto)
      }
    }
    if (pattern != null) {
      val ruleProto =
        com.google.aetherux.protocol.ValidationRule.newBuilder()
          .setRuleType("pattern")
          .setPattern(pattern)
          .apply { if (!title.isNullOrEmpty()) setErrorMessage(title) }
          .build()
      nodeValidationRules.add(ruleProto)
    }
    if (required) {
      val ruleProto =
        com.google.aetherux.protocol.ValidationRule.newBuilder()
          .setRuleType("required")
          .apply { if (!title.isNullOrEmpty()) setErrorMessage(title) }
          .build()
      nodeValidationRules.add(ruleProto)
    }
    if (valueExpr != null) {
      if (valueExpr.isDynamic) {
        stateBindings["value"] = valueExpr
      } else {
        attributes["value"] = stripQuotes(valueExpr.serializeForLegacy())
      }
    }
    if (syncTriggerExpr != null) {
      if (syncTriggerExpr.isDynamic) {
        stateBindings["syncTrigger"] = syncTriggerExpr
      } else {
        attributes["syncTrigger"] = stripQuotes(syncTriggerExpr.serializeForLegacy())
      }
    }
    applyModifier(modifier)
  }
}

open class CheckboxNode(val checkedExpr: AetherExpression, modifier: Modifier = Modifier()) :
  AetherNode("Checkbox") {
  init {
    if (checkedExpr.isDynamic) {
      stateBindings["checked"] = checkedExpr
    } else {
      attributes["checked"] = stripQuotes(checkedExpr.serializeForLegacy())
    }
    applyModifier(modifier)
  }
}

open class SwitchNode(val checkedExpr: AetherExpression? = null, modifier: Modifier = Modifier()) :
  AetherNode("Switch") {
  init {
    if (checkedExpr != null) {
      if (checkedExpr.isDynamic) {
        stateBindings["checked"] = checkedExpr
      } else {
        attributes["checked"] = stripQuotes(checkedExpr.serializeForLegacy())
      }
    }
    applyModifier(modifier)
  }
}

open class SliderNode(
  val valueExpr: AetherExpression? = null,
  val min: Any? = null,
  val max: Any? = null,
  val step: Any? = null,
  modifier: Modifier = Modifier(),
) : AetherNode("Slider") {
  init {
    if (valueExpr != null) {
      if (valueExpr.isDynamic) {
        stateBindings["value"] = valueExpr
      } else {
        attributes["value"] = stripQuotes(valueExpr.serializeForLegacy())
      }
    }
    if (min != null) attributes["min"] = min.toString()
    if (max != null) attributes["max"] = max.toString()
    if (step != null) attributes["step"] = step.toString()
    applyModifier(modifier)
  }
}

open class RadioButtonNode(
  val selectedExpr: AetherExpression? = null,
  val value: String? = null,
  val name: String? = null,
  modifier: Modifier = Modifier(),
) : AetherNode("RadioButton") {
  init {
    if (selectedExpr != null) {
      if (selectedExpr.isDynamic) {
        stateBindings["checked"] = selectedExpr
      } else {
        attributes["checked"] = stripQuotes(selectedExpr.serializeForLegacy())
      }
    }
    if (value != null) attributes["value"] = value
    if (name != null) attributes["name"] = name
    applyModifier(modifier)
  }
}

open class DialogNode(
  visibleKey: String = "",
  modal: Boolean = true,
  backdropBlur: Boolean = true,
  dismissible: Boolean = true,
  modifier: Modifier = Modifier(),
) : AetherNode("Dialog") {
  init {
    attributes["visibleKey"] = visibleKey
    attributes["modal"] = modal.toString()
    attributes["backdropBlur"] = backdropBlur.toString()
    attributes["dismissible"] = dismissible.toString()
    applyModifier(modifier)
  }
}

/** A modal sheet anchored to the bottom edge (`<BottomSheet>`). */
open class BottomSheetNode(
  val visibleKey: String = "",
  val dismissible: Boolean = true,
  modifier: Modifier = Modifier(),
  val modal: Boolean = true,
) : AetherNode("BottomSheet") {
  init {
    applyModifier(modifier)
    attributes["visibleKey"] = visibleKey
    attributes["dismissible"] = dismissible
    attributes["modal"] = modal
  }
}

/** A row of tabs (`<TabList>`). */
open class TabRowNode(val selectedTabIndex: Int = 0, modifier: Modifier = Modifier()) :
  AetherNode("TabList"), RowScope {
  init {
    applyModifier(modifier)
  }

  override fun Modifier.align(alignment: Alignment.Vertical): Modifier =
    this.withStyle("alignSelf", alignment.value)
}

/** One tab (`<Tab selected onClick>`). */
open class TabNode(
  val selected: Boolean = false,
  onClick: AetherAction? = null,
  modifier: Modifier = Modifier(),
  val enabled: Boolean = true,
) : AetherNode("Tab"), BoxScope {
  init {
    attributes["selected"] = selected
    if (!enabled) attributes["disabled"] = "true"
    applyModifier(modifier)
    if (onClick != null) actions["onClick"] = onClick
  }

  override fun Modifier.align(alignment: Alignment): Modifier =
    this.withStyle("alignSelf", alignment.value)
}

open class DrawerNode(
  val visibleKey: String = "",
  val anchor: String = "start",
  val dismissible: Boolean = true,
  modifier: Modifier = Modifier(),
  val modal: Boolean = true,
  val direction: String? = null,
) : AetherNode("Drawer") {
  init {
    applyModifier(modifier)
    attributes["visibleKey"] = visibleKey
    attributes["anchor"] = direction ?: anchor
    attributes["modal"] = modal
    if (dismissible) attributes["dismissible"] = "true"
  }
}

open class SegmentedControlNode(
  val options: List<String> = emptyList(),
  val selected: Any = "",
  modifier: Modifier = Modifier(),
) : AetherNode("SegmentedControl") {
  init {
    applyModifier(modifier)
    for (o in options) {
      selectOptions.add(com.google.aetherux.protocol.SelectOption.newBuilder().setLabel(o).build())
    }
    if (selected is AetherExpression) {
      stateBindings["selected"] = selected
      attributes["selected"] = selected.serializeForLegacy()
    } else {
      attributes["selected"] = selected.toString()
    }
  }
}

interface LazyItemScope {
  fun Modifier.fillParentMaxSize(fraction: Float = 1f): Modifier = this

  fun Modifier.fillParentMaxWidth(fraction: Float = 1f): Modifier = this

  fun Modifier.fillParentMaxHeight(fraction: Float = 1f): Modifier = this

  fun Modifier.animateItemPlacement(): Modifier = this
}

interface LazyListScope {
  fun item(
    key: Any? = null,
    contentType: Any? = null,
    content: @Composable LazyItemScope.() -> Unit,
  )

  fun <T> items(
    items: List<T>,
    key: ((item: T) -> Any)? = null,
    contentType: ((item: T) -> Any)? = null,
    itemContent: @Composable LazyItemScope.(item: T) -> Unit,
  )

  fun items(
    count: Int,
    key: ((index: Int) -> Any)? = null,
    contentType: ((index: Int) -> Any)? = null,
    itemContent: @Composable LazyItemScope.(index: Int) -> Unit,
  )

  fun <T> itemsIndexed(
    items: List<T>,
    key: ((index: Int, item: T) -> Any)? = null,
    contentType: ((index: Int, item: T) -> Any)? = null,
    itemContent: @Composable LazyItemScope.(index: Int, item: T) -> Unit,
  )

  fun items(
    items: Any,
    key: ((item: Any) -> Any)? = null,
    contentType: ((item: Any) -> Any)? = null,
    itemContent: @Composable LazyItemScope.(item: Any) -> Unit,
  )

  fun itemsIndexed(
    items: Any,
    key: ((index: Int, item: Any) -> Any)? = null,
    contentType: ((index: Int, item: Any) -> Any)? = null,
    itemContent: @Composable LazyItemScope.(index: Int, item: Any) -> Unit,
  )
}

open class LazyListNode(
  val isHorizontal: Boolean = false,
  modifier: Modifier = Modifier(),
  val filterQuery: String = "",
  val filterFields: List<String> = emptyList(),
) : AetherNode(if (isHorizontal) "LazyRow" else "LazyColumn"), LazyListScope, LazyItemScope {
  init {
    applyModifier(modifier)
    if (isHorizontal) {
      attributes["direction"] = "horizontal"
    }
    if (filterQuery.isNotEmpty() || filterFields.isNotEmpty()) {
      filterQueryStateKey = filterQuery
      filterMatchFields.addAll(filterFields)
    }
  }

  override fun item(key: Any?, contentType: Any?, content: @Composable LazyItemScope.() -> Unit) {
    val box = BoxNode()
    this.content()
    addChild(box)
  }

  override fun <T> items(
    items: List<T>,
    key: ((item: T) -> Any)?,
    contentType: ((item: T) -> Any)?,
    itemContent: @Composable LazyItemScope.(item: T) -> Unit,
  ) {
    attributes["items"] = items.toString()
    attributes["as"] = "item"
    attributes["indexAs"] = "index"
    val itemBox = BoxNode()
    if (items.isNotEmpty()) {
      this.itemContent(items.first())
    }
    addChild(itemBox)
  }

  override fun items(
    count: Int,
    key: ((index: Int) -> Any)?,
    contentType: ((index: Int) -> Any)?,
    itemContent: @Composable LazyItemScope.(index: Int) -> Unit,
  ) {
    attributes["count"] = count.toString()
    for (i in 0 until count) {
      val itemBox = BoxNode()
      this.itemContent(i)
      addChild(itemBox)
    }
  }

  override fun <T> itemsIndexed(
    items: List<T>,
    key: ((index: Int, item: T) -> Any)?,
    contentType: ((index: Int, item: T) -> Any)?,
    itemContent: @Composable LazyItemScope.(index: Int, item: T) -> Unit,
  ) {
    attributes["items"] = items.toString()
    attributes["as"] = "item"
    attributes["indexAs"] = "index"
    val itemBox = BoxNode()
    if (items.isNotEmpty()) {
      this.itemContent(0, items.first())
    }
    addChild(itemBox)
  }

  override fun items(
    items: Any,
    key: ((item: Any) -> Any)?,
    contentType: ((item: Any) -> Any)?,
    itemContent: @Composable LazyItemScope.(item: Any) -> Unit,
  ) {
    attributes["items"] = items.toString()
    attributes["as"] = "item"
    attributes["indexAs"] = "index"
    val itemBox = BoxNode()
    this.itemContent(Any())
    addChild(itemBox)
  }

  override fun itemsIndexed(
    items: Any,
    key: ((index: Int, item: Any) -> Any)?,
    contentType: ((index: Int, item: Any) -> Any)?,
    itemContent: @Composable LazyItemScope.(index: Int, item: Any) -> Unit,
  ) {
    attributes["items"] = items.toString()
    attributes["as"] = "item"
    attributes["indexAs"] = "index"
    val itemBox = BoxNode()
    this.itemContent(0, Any())
    addChild(itemBox)
  }
}

open class PickerNode(val valueExpr: AetherExpression? = null, modifier: Modifier = Modifier()) :
  AetherNode("Picker") {
  init {
    if (valueExpr != null) {
      if (valueExpr.isDynamic) {
        stateBindings["value"] = valueExpr
      } else {
        attributes["value"] = stripQuotes(valueExpr.serializeForLegacy())
      }
    }
    applyModifier(modifier)
  }
}

open class SelectNode(
  val valueExpr: AetherExpression? = null,
  val name: String? = null,
  val multiple: Boolean = false,
  val disabled: Boolean = false,
  modifier: Modifier = Modifier(),
) : AetherNode("Picker") {
  init {
    if (valueExpr != null) {
      if (valueExpr.isDynamic) {
        stateBindings["value"] = valueExpr
      } else {
        attributes["value"] = stripQuotes(valueExpr.serializeForLegacy())
      }
    }
    if (name != null) attributes["name"] = name
    if (multiple) attributes["multiple"] = "true"
    if (disabled) attributes["disabled"] = "true"
    this.semanticTag = SemanticTag.SEMANTIC_TAG_SELECT
    applyModifier(modifier)
  }
}

open class OptionNode(
  val value: String = "",
  val selected: Boolean = false,
  val disabled: Boolean = false,
  modifier: Modifier = Modifier(),
) : AetherNode("Text") {
  init {
    attributes["value"] = value
    if (selected) attributes["selected"] = "true"
    if (disabled) attributes["disabled"] = "true"
    this.semanticTag = SemanticTag.SEMANTIC_TAG_OPTION
    applyModifier(modifier)
  }
}

open class OptGroupNode(
  val label: String = "",
  val disabled: Boolean = false,
  modifier: Modifier = Modifier(),
) : AetherNode("Column") {
  init {
    attributes["label"] = label
    if (disabled) attributes["disabled"] = "true"
    this.semanticTag = SemanticTag.SEMANTIC_TAG_OPTGROUP
    applyModifier(modifier)
  }
}

open class LabelNode(val forId: String? = null, modifier: Modifier = Modifier()) :
  AetherNode("Text") {
  init {
    if (forId != null) attributes["for"] = forId
    this.semanticTag = SemanticTag.SEMANTIC_TAG_LABEL
    applyModifier(modifier)
  }
}

open class FieldSetNode(val disabled: Boolean = false, modifier: Modifier = Modifier()) :
  AetherNode("Column") {
  init {
    if (disabled) attributes["disabled"] = "true"
    this.semanticTag = SemanticTag.SEMANTIC_TAG_FIELDSET
    applyModifier(modifier)
  }
}

open class LegendNode(modifier: Modifier = Modifier()) : AetherNode("Text") {
  init {
    this.semanticTag = SemanticTag.SEMANTIC_TAG_LEGEND
    applyModifier(modifier)
  }
}

open class DataListNode(val dataListId: String = "", modifier: Modifier = Modifier()) :
  AetherNode("Column") {
  init {
    if (dataListId.isNotEmpty()) attributes["id"] = dataListId
    this.semanticTag = SemanticTag.SEMANTIC_TAG_DATALIST
    applyModifier(modifier)
  }
}

open class OutputNode(
  val name: String? = null,
  val forId: String? = null,
  modifier: Modifier = Modifier(),
) : AetherNode("Text") {
  init {
    if (name != null) attributes["name"] = name
    if (forId != null) attributes["for"] = forId
    this.semanticTag = SemanticTag.SEMANTIC_TAG_OUTPUT
    applyModifier(modifier)
  }
}

open class TextAreaNode(
  val placeholder: String = "",
  val stateKey: String = "",
  val valueExpr: AetherExpression? = null,
  val rows: Int? = null,
  val cols: Int? = null,
  val minlength: Int? = null,
  val maxlength: Int? = null,
  val readonly: Boolean = false,
  val disabled: Boolean = false,
  val autofocus: Boolean = false,
  modifier: Modifier = Modifier(),
) : AetherNode("Input") {
  init {
    attributes["placeholder"] = placeholder
    attributes["stateKey"] = stateKey
    attributes["multiline"] = true
    if (rows != null) attributes["rows"] = rows.toString()
    if (cols != null) attributes["cols"] = cols.toString()
    if (minlength != null) attributes["minlength"] = minlength.toString()
    if (maxlength != null) attributes["maxlength"] = maxlength.toString()
    if (readonly) attributes["readonly"] = "true"
    if (disabled) attributes["disabled"] = "true"
    if (autofocus) attributes["autofocus"] = "true"
    if (valueExpr != null) {
      if (valueExpr.isDynamic) {
        stateBindings["value"] = valueExpr
      } else {
        attributes["value"] = stripQuotes(valueExpr.serializeForLegacy())
      }
    }
    this.semanticTag = SemanticTag.SEMANTIC_TAG_TEXTAREA
    applyModifier(modifier)
  }
}

open class DatePickerNode(
  val valueExpr: AetherExpression? = null,
  val min: String? = null,
  val max: String? = null,
  modifier: Modifier = Modifier(),
) : AetherNode("DatePicker") {
  init {
    if (valueExpr != null) {
      if (valueExpr.isDynamic) {
        stateBindings["value"] = valueExpr
      } else {
        attributes["value"] = stripQuotes(valueExpr.serializeForLegacy())
      }
    }
    if (min != null) attributes["min"] = min
    if (max != null) attributes["max"] = max
    applyModifier(modifier)
  }
}

open class DetailsNode(val open: Boolean = false, modifier: Modifier = Modifier()) :
  AetherNode("Details") {
  init {
    this.semanticTag = SemanticTag.SEMANTIC_TAG_DETAILS
    var mod = modifier.a11yRole("group")
    if (open) mod = mod.attr("open", "true")
    applyModifier(mod)
  }
}

open class SummaryNode(modifier: Modifier = Modifier()) : AetherNode("Summary") {
  init {
    this.semanticTag = SemanticTag.SEMANTIC_TAG_SUMMARY
    applyModifier(modifier.a11yRole("button"))
  }
}

open class ProgressBarNode(
  val value: Any? = null,
  val max: Double = 1.0,
  modifier: Modifier = Modifier(),
) : AetherNode("ProgressBar") {
  init {
    this.semanticTag = SemanticTag.SEMANTIC_TAG_PROGRESS
    var mod = modifier.a11yRole("progressbar")
    if (value != null) {
      if (value is AetherExpression && value.isDynamic) {
        stateBindings["value"] = value
      } else {
        mod = mod.attr("value", value.toString())
      }
    }
    mod = mod.attr("max", max.toString())
    applyModifier(mod)
  }
}

open class GaugeNode(
  val value: Any = 0.0,
  val min: Double = 0.0,
  val max: Double = 1.0,
  val low: Double? = null,
  val high: Double? = null,
  val optimum: Double? = null,
  modifier: Modifier = Modifier(),
) : AetherNode("Gauge") {
  init {
    this.semanticTag = SemanticTag.SEMANTIC_TAG_METER
    var mod = modifier.a11yRole("meter")
    if (value is AetherExpression && value.isDynamic) {
      stateBindings["value"] = value
    } else {
      mod = mod.attr("value", value.toString())
    }
    mod = mod.attr("min", min.toString()).attr("max", max.toString())
    if (low != null) mod = mod.attr("low", low.toString())
    if (high != null) mod = mod.attr("high", high.toString())
    if (optimum != null) mod = mod.attr("optimum", optimum.toString())
    applyModifier(mod)
  }
}

/**
 * Now-playing metadata for a `Video` / `Audio` (STATE_SEMANTICS.md §23): the lock screen, the media
 * notification and remote controls show it while the node owns the app's media session. Each field
 * is a literal or a bound expression.
 */
class MediaSession(
  val title: Any = "",
  /** The artist, or the channel name for a video. */
  val artist: Any = "",
  val album: Any = "",
  /** An http(s) image URL. */
  val artwork: Any = "",
  /** Seconds; 0 uses the player's own duration. */
  val duration: Any = 0.0,
)

/** What the session owner does when the app goes to the background (`media.background_audio`). */
enum class MediaBackground {
  None,
  Audio,
}

/** When a `Video` enters picture-in-picture (`media.pip`). */
enum class Pip {
  None,
  Manual,
  Auto,
}

/** Writes the media-session props of a `Video` / `Audio` as the FIR compiler lowers them. */
internal fun AetherNode.applyMediaSessionProps(
  mediaSession: MediaSession?,
  background: MediaBackground,
  pip: Pip,
  remotePlayback: Boolean,
) {
  if (mediaSession != null) {
    attributes["mediaSession"] = true
    for ((field, v) in
      listOf(
        "title" to mediaSession.title,
        "artist" to mediaSession.artist,
        "album" to mediaSession.album,
        "artwork" to mediaSession.artwork,
        "duration" to mediaSession.duration,
      )) {
      if (v is AetherExpression && v.isDynamic) {
        stateBindings["mediaSession.$field"] = v
      } else if (v.toString().isNotEmpty() && !(field == "duration" && v.toString() == "0.0")) {
        attributes["mediaSession.$field"] = v.toString()
      }
    }
  }
  if (background == MediaBackground.Audio) attributes["background"] = "audio"
  if (pip != Pip.None) attributes["pip"] = pip.name.lowercase()
  if (remotePlayback) attributes["remotePlayback"] = true
}

open class VideoNode(
  val src: Any = "",
  val poster: String = "",
  val recycler: Boolean = false,
  val autoPlay: Boolean = false,
  val autoplay: Boolean = false,
  val controls: Boolean = true,
  val muted: Boolean = false,
  val loop: Boolean = false,
  modifier: Modifier = Modifier(),
  val playbackRate: Float = 1.0f,
  val mediaSession: MediaSession? = null,
  val background: MediaBackground = MediaBackground.None,
  val pip: Pip = Pip.None,
  val remotePlayback: Boolean = false,
) : AetherNode("Video") {
  init {
    applyMediaSessionProps(mediaSession, background, pip, remotePlayback)
    classes.add("video")
    if (src is AetherExpression) {
      stateBindings["src"] = src
    } else if (src.toString().isNotEmpty()) {
      attributes["src"] = src.toString()
    }
    if (poster.isNotEmpty()) attributes["poster"] = poster
    if (recycler) attributes["recycler"] = true
    if (autoPlay || autoplay) attributes["autoplay"] = true
    if (controls) attributes["controls"] = true
    if (muted) attributes["muted"] = true
    if (loop) attributes["loop"] = true
    if (playbackRate != 1.0f) attributes["playbackRate"] = playbackRate
    applyModifier(modifier)
  }
}

open class AudioNode(
  val src: Any = "",
  val controls: Boolean = true,
  val loop: Boolean = false,
  val autoPlay: Boolean = false,
  val autoplay: Boolean = false,
  val muted: Boolean = false,
  modifier: Modifier = Modifier(),
  val mediaSession: MediaSession? = null,
  val background: MediaBackground = MediaBackground.None,
  val remotePlayback: Boolean = false,
) : AetherNode("Audio") {
  init {
    applyMediaSessionProps(mediaSession, background, Pip.None, remotePlayback)
    classes.add("audio")
    if (src is AetherExpression) {
      stateBindings["src"] = src
    } else if (src.toString().isNotEmpty()) {
      attributes["src"] = src.toString()
    }
    if (controls) attributes["controls"] = true
    if (loop) attributes["loop"] = true
    if (autoPlay || autoplay) attributes["autoplay"] = true
    if (muted) attributes["muted"] = true
    applyModifier(modifier)
  }
}

open class SvgNode(
  val viewBox: String? = null,
  val width: Any? = null,
  val height: Any? = null,
  val preserveAspectRatio: String? = null,
  val animate: Any? = null,
  val targetFps: Int? = null,
  modifier: Modifier = Modifier(),
) : AetherNode("Svg") {
  init {
    applyModifier(modifier)
    if (viewBox != null) attributes["viewBox"] = viewBox
    if (width != null) attributes["width"] = width.toString()
    if (height != null) attributes["height"] = height.toString()
    if (preserveAspectRatio != null) attributes["preserveAspectRatio"] = preserveAspectRatio
    if (animate != null) attributes["animate"] = animate
    if (targetFps != null) attributes["targetFps"] = targetFps
  }

  @Composable
  fun Animate(
    attributeName: String,
    from: Any? = null,
    to: Any? = null,
    values: String? = null,
    dur: String? = null,
    begin: String? = null,
    repeatCount: Any? = null,
    calcMode: String? = null,
    keyTimes: String? = null,
    keySplines: String? = null,
    additive: String? = null,
    fill: String? = null,
    modifier: Modifier = Modifier,
  ): SvgChildNode {
    val child = SvgChildNode("animate", modifier)
    addChild(child)
    return child
  }

  @Composable
  fun SvgAnimate(
    attributeName: String,
    from: Any? = null,
    to: Any? = null,
    values: String? = null,
    dur: String? = null,
    begin: String? = null,
    repeatCount: Any? = null,
    calcMode: String? = null,
    keyTimes: String? = null,
    keySplines: String? = null,
    additive: String? = null,
    fill: String? = null,
    modifier: Modifier = Modifier,
  ): SvgChildNode =
    Animate(
      attributeName,
      from,
      to,
      values,
      dur,
      begin,
      repeatCount,
      calcMode,
      keyTimes,
      keySplines,
      additive,
      fill,
      modifier,
    )

  @Composable
  fun AnimateTransform(
    attributeName: String = "transform",
    type: String = "rotate",
    from: Any? = null,
    to: Any? = null,
    values: String? = null,
    dur: String? = null,
    begin: String? = null,
    repeatCount: Any? = null,
    calcMode: String? = null,
    keyTimes: String? = null,
    keySplines: String? = null,
    additive: String? = null,
    fill: String? = null,
    modifier: Modifier = Modifier,
  ): SvgChildNode {
    val child = SvgChildNode("animateTransform", modifier)
    addChild(child)
    return child
  }

  @Composable
  fun SvgAnimateTransform(
    attributeName: String = "transform",
    type: String = "rotate",
    from: Any? = null,
    to: Any? = null,
    values: String? = null,
    dur: String? = null,
    begin: String? = null,
    repeatCount: Any? = null,
    calcMode: String? = null,
    keyTimes: String? = null,
    keySplines: String? = null,
    additive: String? = null,
    fill: String? = null,
    modifier: Modifier = Modifier,
  ): SvgChildNode =
    AnimateTransform(
      attributeName,
      type,
      from,
      to,
      values,
      dur,
      begin,
      repeatCount,
      calcMode,
      keyTimes,
      keySplines,
      additive,
      fill,
      modifier,
    )
}

open class SvgChildNode(val tag: String, modifier: Modifier = Modifier()) : AetherNode("SvgChild") {
  init {
    attributes["svgTag"] = tag
    applyModifier(modifier)
  }
}

open class HTMLNode(val sourceHTML: String, modifier: Modifier = Modifier()) : AetherNode("HTML") {
  init {
    classes.add("iframe")
    attributes["sourceHTML"] = sourceHTML
    applyModifier(modifier)
  }
}

open class CanvasNode(val canvasCommands: AetherExpression, modifier: Modifier = Modifier()) :
  AetherNode("Canvas") {
  constructor(
    canvasCommands: Any,
    modifier: Modifier = Modifier(),
  ) : this(
    if (canvasCommands is AetherExpression) canvasCommands else Literal(canvasCommands.toString()),
    modifier,
  )

  init {
    classes.add("canvas")
    if (canvasCommands.isDynamic) {
      stateBindings["canvas_commands"] = canvasCommands
    } else {
      attributes["canvas_commands"] = stripQuotes(canvasCommands.serializeForLegacy())
    }
    applyModifier(modifier)
  }
}

open class FallbackNode(modifier: Modifier = Modifier()) : AetherNode("Fallback") {
  init {
    applyModifier(modifier)
  }
}

open class NativeMapViewNode(
  val latitude: String,
  val longitude: String,
  val zoom: String,
  modifier: Modifier = Modifier(),
) : AetherNode("NativeMapView") {
  init {
    attributes["latitude"] = latitude
    attributes["longitude"] = longitude
    attributes["zoom"] = zoom
    applyModifier(modifier)
  }

  fun fallback(content: FallbackNode.() -> Unit = {}): FallbackNode {
    val node = FallbackNode()
    node.content()
    addChild(node)
    return node
  }
}

open class GoogleMapsViewportNode(
  val latitude: String,
  val longitude: String,
  val zoom: String,
  modifier: Modifier = Modifier(),
) : AetherNode("GoogleMapsViewport") {
  init {
    attributes["latitude"] = latitude
    attributes["longitude"] = longitude
    attributes["zoom"] = zoom
    applyModifier(modifier)
  }

  fun fallback(content: FallbackNode.() -> Unit = {}): FallbackNode {
    val node = FallbackNode()
    node.content()
    addChild(node)
    return node
  }
}

// Table nodes
open class TableNode(modifier: Modifier = Modifier()) : AetherNode("Table") {
  init {
    applyModifier(modifier.className("table").a11yRole("table"))
  }
}

open class TheadNode(modifier: Modifier = Modifier()) : AetherNode("Thead") {
  init {
    applyModifier(modifier.className("thead").a11yRole("rowgroup"))
  }
}

open class TbodyNode(modifier: Modifier = Modifier()) : AetherNode("Tbody") {
  init {
    applyModifier(modifier.className("tbody").a11yRole("rowgroup"))
  }
}

open class TfootNode(modifier: Modifier = Modifier()) : AetherNode("Tfoot") {
  init {
    applyModifier(modifier.className("tfoot").a11yRole("rowgroup"))
  }
}

open class TableRowNode(modifier: Modifier = Modifier()) : AetherNode("TableRow") {
  init {
    applyModifier(modifier.className("tr").a11yRole("row"))
  }
}

open class TableHeaderNode(modifier: Modifier = Modifier()) : AetherNode("TableHeader") {
  init {
    applyModifier(modifier.className("th").a11yRole("columnheader"))
  }
}

open class TableCellNode(modifier: Modifier = Modifier()) : AetherNode("TableCell") {
  init {
    applyModifier(modifier.className("td").a11yRole("cell"))
  }
}

open class TableCaptionNode(modifier: Modifier = Modifier()) : AetherNode("TableCaption") {
  init {
    applyModifier(modifier.className("caption"))
  }
}

open class ColGroupNode(modifier: Modifier = Modifier()) : AetherNode("ColGroup") {
  init {
    applyModifier(modifier.className("colgroup"))
  }
}

open class ColNode(modifier: Modifier = Modifier()) : AetherNode("Col") {
  init {
    applyModifier(modifier.className("col"))
  }
}

open class LazyViewNode(val lazyTargetUrl: String, modifier: Modifier = Modifier()) :
  AetherNode("LazyView") {
  init {
    attributes["lazyTargetUrl"] = lazyTargetUrl
    applyModifier(modifier)
  }
}
