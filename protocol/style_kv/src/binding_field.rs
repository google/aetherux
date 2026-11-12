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

//! `BindingField`: the closed set of built-in `UINode` properties a `StateBinding` can target.
//!
//! Mirrors [`crate::StyleField`] on `StyleOverride`: compilers emit `StateBinding.field` for
//! closed-set built-in `UINode` attributes and leave `StateBinding.key` empty. Open-ended keys
//! (`component_props` on `Custom` / `NativeView`, `data-*` attributes, and `run:<id>:<field>`
//! styled-run bindings) continue to use `StateBinding.key`.

use layout_rust_proto::{BindingField, StateBindingView};

/// Metadata for a [`BindingField`] enum value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BindingFieldSpec {
    pub field: BindingField,
    /// Canonical attribute key used by Web SSR `data-ae-bind` and client binding maps.
    pub key: &'static str,
}

macro_rules! spec {
    ($variant:ident, $key:literal) => {
        BindingFieldSpec { field: BindingField::$variant, key: $key }
    };
}

/// Every [`BindingField`] (1..=110) in proto tag order (`idx == (field as usize) - 1`).
#[rustfmt::skip]
pub const BINDING_FIELD_SPECS: &[BindingFieldSpec] = &[
    // Content & value (1-8)
    spec!(Value, "value"),
    spec!(RichRuns, "__ae_rich_runs"),
    spec!(Attributed, "__ae_attributed"),
    spec!(TruncationText, "__ae_truncation_text"),
    spec!(CustomType, "custom_type"),
    spec!(Url, "url"),
    spec!(HtmlSource, "html_source"),
    spec!(NodeTitle, "title"),

    // Form & input controls (9-31)
    spec!(InputPlaceholder, "placeholder"),
    spec!(InputStateKey, "stateKey"),
    spec!(InputSyncDebounceMs, "syncDebounceMs"),
    spec!(InputType, "type"),
    spec!(InputMultiline, "multiline"),
    spec!(Checked, "checked"),
    spec!(Disabled, "disabled"),
    spec!(ReadOnly, "readonly"),
    spec!(AutoFocus, "autofocus"),
    spec!(MinValue, "min"),
    spec!(MaxValue, "max"),
    spec!(ValueStep, "step"),
    spec!(ProgressValue, "progress"),
    spec!(FormFieldName, "name"),
    spec!(FormId, "form"),
    spec!(LabelsNodeId, "for"),
    spec!(MinLength, "minlength"),
    spec!(MaxLength, "maxlength"),
    spec!(InputMode, "inputMode"),
    spec!(EnterKeyHint, "enterKeyHint"),
    spec!(AutoCorrect, "autoCorrect"),
    spec!(IsSelected, "selected"),
    spec!(DatalistId, "list"),

    // Component variant & size (32-33)
    spec!(Variant, "variant"),
    spec!(Size, "size"),

    // Media & image (34-43)
    spec!(ImageAlt, "alt"),
    spec!(ImageAspectScale, "aspectScale"),
    spec!(ImageSrcset, "srcset"),
    spec!(ImageSizes, "sizes"),
    spec!(ImageErrorPlaceholder, "imageErrorPlaceholder"),
    spec!(MediaPoster, "poster"),
    spec!(CameraFacing, "cameraFacing"),
    spec!(ImageFadeTransition, "imageFadeTransition"),
    spec!(ImagePlaybackPlaying, "imagePlaybackPlaying"),
    spec!(ScaleToFit, "scaleToFit"),

    // Visibility, structure & i18n (44-60)
    spec!(ConditionalRender, "conditional_render"),
    spec!(Hidden, "hidden"),
    spec!(Inert, "inert"),
    spec!(DetailsOpen, "open"),
    spec!(DialogVisibleKey, "visibleKey"),
    spec!(DrawerDirection, "drawerDirection"),
    spec!(Dir, "dir"),
    spec!(Lang, "lang"),
    spec!(ClassSelectors, "className"),
    spec!(TabIndex, "tabIndex"),
    spec!(ContentEditable, "contentEditable"),
    spec!(Draggable, "draggable"),
    spec!(PopoverMode, "popover"),
    spec!(PopoverTargetId, "popovertarget"),
    spec!(PopoverTargetAction, "popovertargetaction"),
    spec!(ListStart, "start"),
    spec!(ListReversed, "reversed"),

    // Scroll, gesture, animation, slider & link (61-80)
    spec!(ScrollIsLoadingKey, "scrollIsLoadingKey"),
    spec!(ScrollVirtualized, "scrollVirtualized"),
    spec!(ScrollEndReachedThreshold, "scrollEndReachedThreshold"),
    spec!(DisableNestedScroll, "disableNestedScroll"),
    spec!(ScrollOverscrollMode, "scrollOverscrollMode"),
    spec!(SafeAreaScrollInsets, "safeAreaScrollInsets"),
    spec!(InitialScrollX, "initialScrollX"),
    spec!(InitialScrollY, "initialScrollY"),
    spec!(GestureDragXKey, "gestureDragXKey"),
    spec!(GestureDragYKey, "gestureDragYKey"),
    spec!(AnimationCurve, "animationCurve"),
    spec!(AnimationDurationMs, "animationDurationMs"),
    spec!(AnimationTriggerStateKey, "animationTriggerStateKey"),
    spec!(SliderShowValueLabel, "sliderShowValueLabel"),
    spec!(SliderThumbHollowAtStart, "sliderThumbHollowAtStart"),
    spec!(SliderTickVisibility, "sliderTickVisibility"),
    spec!(SliderHapticFeedback, "sliderHapticFeedback"),
    spec!(LinkActiveColor, "linkActiveColor"),
    spec!(HighlightPaddingHorizontal, "highlightPaddingHorizontal"),
    spec!(HighlightPaddingVertical, "highlightPaddingVertical"),

    // Accessibility (81-106)
    spec!(A11YLabel, "a11yLabel"),
    spec!(A11YHint, "a11yHint"),
    spec!(A11YRole, "a11yRole"),
    spec!(A11YHeadingLevel, "a11yHeadingLevel"),
    spec!(A11YExpanded, "a11yExpanded"),
    spec!(A11YHidden, "a11yHidden"),
    spec!(A11YIsContainer, "a11yIsContainer"),
    spec!(A11YChecked, "a11yChecked"),
    spec!(A11YSelected, "a11ySelected"),
    spec!(A11YDisabled, "a11yDisabled"),
    spec!(A11YReadonly, "a11yReadonly"),
    spec!(A11YRequired, "a11yRequired"),
    spec!(A11YInvalid, "a11yInvalid"),
    spec!(A11YPressed, "a11yPressed"),
    spec!(A11YBusy, "a11yBusy"),
    spec!(A11YModal, "a11yModal"),
    spec!(A11YValueMin, "a11yValueMin"),
    spec!(A11YValueMax, "a11yValueMax"),
    spec!(A11YValueNow, "a11yValueNow"),
    spec!(A11YValueText, "a11yValueText"),
    spec!(A11YControls, "a11yControls"),
    spec!(A11YLabelledBy, "a11yLabelledBy"),
    spec!(A11YCurrent, "a11yCurrent"),
    spec!(A11YActivationPointX, "a11yActivationPointX"),
    spec!(A11YActivationPointY, "a11yActivationPointY"),
    spec!(A11YLive, "a11yLive"),

    // Tracking / VE logging (107-110)
    spec!(TrackingId, "trackingId"),
    spec!(TrackingType, "trackingType"),
    spec!(TrackingDescription, "trackingDescription"),
    spec!(LoggingPayload, "loggingPayload"),
];

/// O(1) lookup of a [`BindingField`]'s specification by enum value.
#[inline]
pub fn binding_field_spec(field: BindingField) -> Option<&'static BindingFieldSpec> {
    let idx = i32::from(field);
    if idx <= 0 {
        return None;
    }
    BINDING_FIELD_SPECS.get((idx as usize) - 1)
}

/// O(1) lookup of a [`BindingField`]'s specification by numeric proto tag.
#[inline]
pub fn binding_field_spec_by_number(number: i32) -> Option<&'static BindingFieldSpec> {
    if number <= 0 {
        return None;
    }
    BINDING_FIELD_SPECS.get((number as usize) - 1)
}

/// Maps an attribute key (or compiler-accepted spelling) to its typed [`BindingField`].
/// Returns `None` for open-ended keys (`component_props` on `Custom` / `NativeView`, `data-*`,
/// `run:<id>:<field>`, or `class=<name>` toggles).
pub fn binding_field_for_key(key: &str) -> Option<BindingField> {
    Some(match key {
        // Content & value
        "value" | "text" | "textValue" => BindingField::Value,
        "__ae_rich_runs" | "__aether_rich_runs" | "richRuns" | "rich_runs" => {
            BindingField::RichRuns
        }
        "__ae_attributed" | "__aether_attributed" | "attributed" => BindingField::Attributed,
        "__ae_truncation_text"
        | "__aether_truncation_text"
        | "truncationText"
        | "truncation_text" => BindingField::TruncationText,
        "custom_type" | "customType" => BindingField::CustomType,
        "url" | "src" | "href" => BindingField::Url,
        "html_source" | "html" | "htmlSource" | "sourceHTML" | "srcdoc" => BindingField::HtmlSource,
        "title" | "nodeTitle" | "node_title" => BindingField::NodeTitle,

        // Form & input controls
        "placeholder" | "inputPlaceholder" | "input_placeholder" => BindingField::InputPlaceholder,
        "stateKey" | "inputStateKey" | "state_key" | "state-key" => BindingField::InputStateKey,
        "syncDebounceMs" | "inputSyncDebounceMs" => BindingField::InputSyncDebounceMs,
        "type" | "inputType" => BindingField::InputType,
        "multiline" | "inputMultiline" => BindingField::InputMultiline,
        "checked" => BindingField::Checked,
        "disabled" => BindingField::Disabled,
        "readonly" | "readOnly" => BindingField::ReadOnly,
        "autofocus" | "autoFocus" => BindingField::AutoFocus,
        "min" => BindingField::MinValue,
        "max" => BindingField::MaxValue,
        "step" => BindingField::ValueStep,
        "progress" | "progressValue" => BindingField::ProgressValue,
        "name" | "formFieldName" => BindingField::FormFieldName,
        "form" | "formId" => BindingField::FormId,
        "for" | "htmlFor" | "labelsNodeId" => BindingField::LabelsNodeId,
        "minlength" | "minLength" => BindingField::MinLength,
        "maxlength" | "maxLength" => BindingField::MaxLength,
        "inputMode" | "inputmode" => BindingField::InputMode,
        "enterKeyHint" | "enterkeyhint" => BindingField::EnterKeyHint,
        "autoCorrect" | "autocorrect" => BindingField::AutoCorrect,
        "selected" | "isSelected" => BindingField::IsSelected,
        "list" | "datalistId" => BindingField::DatalistId,

        // Component variant & size
        "variant" => BindingField::Variant,
        "size" => BindingField::Size,

        // Media & image
        "alt" | "imageAlt" | "image_alt" => BindingField::ImageAlt,
        "aspectScale" | "imageAspectScale" | "objectFit" | "object-fit" => {
            BindingField::ImageAspectScale
        }
        "srcset" | "srcSet" | "imageSrcset" => BindingField::ImageSrcset,
        "sizes" | "imageSizes" => BindingField::ImageSizes,
        "imageErrorPlaceholder"
        | "image_error_placeholder"
        | "errorPlaceholder"
        | "errorImage"
        | "error_image" => BindingField::ImageErrorPlaceholder,
        "poster" | "mediaPoster" => BindingField::MediaPoster,
        "cameraFacing" | "camera_facing" | "camera-facing" | "facing" => BindingField::CameraFacing,
        "imageFadeTransition" | "image_fade_transition" => BindingField::ImageFadeTransition,
        "imagePlaybackPlaying" | "image_playback_playing" => BindingField::ImagePlaybackPlaying,
        "scaleToFit" | "scale_to_fit" => BindingField::ScaleToFit,

        // Visibility, structure & i18n
        "conditional_render" | "conditionalRender" => BindingField::ConditionalRender,
        "hidden" => BindingField::Hidden,
        "inert" => BindingField::Inert,
        "open" | "detailsOpen" => BindingField::DetailsOpen,
        "visibleKey" | "visible_key" | "dialogVisibleKey" | "drawerVisibleKey" | "visible" => {
            BindingField::DialogVisibleKey
        }
        "drawerDirection" => BindingField::DrawerDirection,
        "dir" | "layoutDirection" | "layout_direction" => BindingField::Dir,
        "lang" | "languageTag" | "language_tag" => BindingField::Lang,
        "className" | "class" | "classSelectors" => BindingField::ClassSelectors,
        "tabIndex" | "tabindex" => BindingField::TabIndex,
        "contentEditable" | "contenteditable" => BindingField::ContentEditable,
        "draggable" => BindingField::Draggable,
        "popover" => BindingField::PopoverMode,
        "popovertarget" | "popoverTarget" => BindingField::PopoverTargetId,
        "popovertargetaction" | "popoverTargetAction" => BindingField::PopoverTargetAction,
        "start" => BindingField::ListStart,
        "reversed" => BindingField::ListReversed,

        // Scroll, gesture, animation, slider & link
        "scrollIsLoadingKey" => BindingField::ScrollIsLoadingKey,
        "scrollVirtualized" | "virtualized" | "virtual" => BindingField::ScrollVirtualized,
        "scrollEndReachedThreshold" | "endReachedThreshold" => {
            BindingField::ScrollEndReachedThreshold
        }
        "disableNestedScroll" | "disable_nested_scroll" => BindingField::DisableNestedScroll,
        "scrollOverscrollMode" | "scroll_overscroll_mode" => BindingField::ScrollOverscrollMode,
        "safeAreaScrollInsets" | "safe_area_scroll_insets" => BindingField::SafeAreaScrollInsets,
        "initialScrollX" | "initial_scroll_x" => BindingField::InitialScrollX,
        "initialScrollY" | "initial_scroll_y" => BindingField::InitialScrollY,
        "gestureDragXKey" => BindingField::GestureDragXKey,
        "gestureDragYKey" => BindingField::GestureDragYKey,
        "animationCurve" | "animation-curve" => BindingField::AnimationCurve,
        "animationDurationMs" | "animation-duration" => BindingField::AnimationDurationMs,
        "animationTriggerStateKey"
        | "animation_trigger_state_key"
        | "animation-trigger-state-key"
        | "animationTriggerKey"
        | "trigger_state_key" => BindingField::AnimationTriggerStateKey,
        "sliderShowValueLabel" | "slider_show_value_label" => BindingField::SliderShowValueLabel,
        "sliderThumbHollowAtStart" | "slider_thumb_hollow_at_start" => {
            BindingField::SliderThumbHollowAtStart
        }
        "sliderTickVisibility" | "slider_tick_visibility" => BindingField::SliderTickVisibility,
        "sliderHapticFeedback" | "slider_haptic_feedback" => BindingField::SliderHapticFeedback,
        "linkActiveColor" | "linkFeedbackColor" | "link_active_color" => {
            BindingField::LinkActiveColor
        }
        "highlightPaddingHorizontal" | "highlight_padding_horizontal" => {
            BindingField::HighlightPaddingHorizontal
        }
        "highlightPaddingVertical" | "highlight_padding_vertical" => {
            BindingField::HighlightPaddingVertical
        }

        // Accessibility
        "a11yLabel" | "a11y-label" | "aria-label" | "a11y_label" | "accessibilityLabel" => {
            BindingField::A11YLabel
        }
        "a11yHint" | "a11y-hint" | "aria-describedby" | "aria-description" | "a11y_hint"
        | "accessibilityHint" => BindingField::A11YHint,
        "a11yRole" | "a11y-role" | "role" => BindingField::A11YRole,
        "a11yHeadingLevel" | "headingLevel" => BindingField::A11YHeadingLevel,
        "a11yExpanded" | "aria-expanded" => BindingField::A11YExpanded,
        "a11yHidden" | "aria-hidden" => BindingField::A11YHidden,
        "a11yIsContainer" | "a11y_is_container" | "a11y-is-container" => {
            BindingField::A11YIsContainer
        }
        "a11yChecked" | "aria-checked" | "ariaChecked" => BindingField::A11YChecked,
        "a11ySelected" | "aria-selected" | "ariaSelected" => BindingField::A11YSelected,
        "a11yDisabled" | "aria-disabled" | "ariaDisabled" => BindingField::A11YDisabled,
        "a11yReadonly" | "aria-readonly" | "ariaReadOnly" => BindingField::A11YReadonly,
        "a11yRequired" | "aria-required" | "ariaRequired" => BindingField::A11YRequired,
        "a11yInvalid" | "aria-invalid" | "ariaInvalid" => BindingField::A11YInvalid,
        "a11yPressed" | "aria-pressed" | "ariaPressed" => BindingField::A11YPressed,
        "a11yBusy" | "aria-busy" | "ariaBusy" => BindingField::A11YBusy,
        "a11yModal" | "aria-modal" | "ariaModal" => BindingField::A11YModal,
        "a11yValueMin" | "aria-valuemin" | "ariaValueMin" => BindingField::A11YValueMin,
        "a11yValueMax" | "aria-valuemax" | "ariaValueMax" => BindingField::A11YValueMax,
        "a11yValueNow" | "aria-valuenow" | "ariaValueNow" => BindingField::A11YValueNow,
        "a11yValueText" | "aria-valuetext" | "ariaValueText" => BindingField::A11YValueText,
        "a11yControls" | "aria-controls" | "ariaControls" => BindingField::A11YControls,
        "a11yLabelledBy" | "aria-labelledby" | "ariaLabelledBy" => BindingField::A11YLabelledBy,
        "a11yCurrent" | "aria-current" | "ariaCurrent" => BindingField::A11YCurrent,
        "a11yActivationPointX" | "a11y_activation_point_x" | "a11y-activation-point-x" => {
            BindingField::A11YActivationPointX
        }
        "a11yActivationPointY" | "a11y_activation_point_y" | "a11y-activation-point-y" => {
            BindingField::A11YActivationPointY
        }
        "a11yLive" | "a11y-live" | "aria-live" => BindingField::A11YLive,

        // Tracking / VE logging
        "trackingId" | "tracking_id" | "data-track-id" | "data-ve-id" | "ve" => {
            BindingField::TrackingId
        }
        "trackingType" | "tracking_type" | "data-track-type" | "data-ve-type" => {
            BindingField::TrackingType
        }
        "trackingDescription" | "tracking_description" | "data-track-desc" | "data-ved" | "ved" => {
            BindingField::TrackingDescription
        }
        "loggingPayload" | "logging_payload" | "data-logging-payload" => {
            BindingField::LoggingPayload
        }

        _ => return None,
    })
}

/// Returns the effective [`BindingField`] of `binding`: its typed `field` when set, else
/// [`binding_field_for_key`] on its legacy `key`.
#[inline]
pub fn effective_binding_field(binding: StateBindingView<'_>) -> Option<BindingField> {
    let f = binding.field();
    if f != BindingField::Unspecified {
        return Some(f);
    }
    let key = binding.key().to_str().unwrap_or("");
    if key.is_empty() {
        None
    } else {
        binding_field_for_key(key)
    }
}

/// Returns the effective canonical key string of `binding`: the canonical key of `binding.field()`
/// when set, else `binding.key()`.
#[inline]
pub fn effective_binding_key<'a>(binding: StateBindingView<'a>) -> &'a str {
    let f = binding.field();
    if let Some(spec) = binding_field_spec(f) {
        return spec.key;
    }
    binding.key().to_str().unwrap_or("")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn specs_are_indexed_by_proto_number_and_round_trip() {
        for (i, spec) in BINDING_FIELD_SPECS.iter().enumerate() {
            assert_eq!(i32::from(spec.field), (i + 1) as i32, "spec index mismatch for {:?}", spec);
            assert_eq!(binding_field_spec(spec.field), Some(spec));
            assert_eq!(
                binding_field_for_key(spec.key),
                Some(spec.field),
                "canonical key `{}` must round-trip to {:?}",
                spec.key,
                spec.field
            );
        }
    }
}
