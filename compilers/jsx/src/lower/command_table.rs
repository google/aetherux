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

//! The command table (Stage 5.2): which native command a handler's call
//! spells, and what each command's options object may say.
//!
//! [`COMMANDS`] is one row per callee spelling -- `Aether.share`,
//! `navigator.share`, `share` -- in path order, so [`lookup`] is one binary
//! search over the callee path where the cascade it replaced compared the
//! path against 41 `matches!` arms in turn. A row names a [`Cmd`], and the
//! `Cmd` knows its [`Turn`]: the group of the old cascade its arm belonged
//! to. The turns still run in the cascade's order (`lower_call_command` in
//! `commands.rs`), because a few spellings are decided by the symbol table
//! rather than the path -- a `refetch` destructured from `useQuery`, a
//! router's own name, the request function of `useCameraPermissions()` --
//! and those sit *between* the static arms: `refetch()` bound at a hook is
//! the hook's resource, not the `refetch(id)` spelling; a router named
//! `focus` is a navigation. Keeping the turns keeps every such tie resolved
//! as it was.
//!
//! The options objects are tables too: an [`Options`] per command -- the
//! command as the findings name it, its rows, the text an `AE2105` lists the
//! accepted names with, and the options the command's own API takes that
//! the wire has no field for yet (`AE2104`, not a typo) -- and each
//! [`OptRow`] a spelling group, the label the findings give its value ("The
//! share title"), and the [`OptKind`] that reads it. `apply_options` in
//! `commands.rs` is the one walker; the kind decides how the value is read
//! and what a value outside the kind is, and an [`OptVocab`]'s words and the
//! text the finding lists them with sit in the same row, so the match and
//! the message cannot drift. Options with rules of their own -- a nested
//! handler, a CEL value, a flag that is uncarried only when set -- are
//! [`OptKind::Custom`] and live at the bottom of this file.
//!
//! What stayed code: the positional arguments. Their grammars are irregular
//! -- `scrollTo(x, y)` against `scrollTo(ref, { top })`, `alert(title,
//! message, buttons)`, `dispatchAction(url, params, cb, cb, options)`, the
//! member spellings whose target is the receiver -- and a table of them
//! would be a second little language for thirty-odd call shapes. Each family
//! is one short method in `commands.rs` that reads its arguments and hands
//! any options object to the table.
//!
//! The rows replaced the cascade arm for arm; every spelling it handled is a
//! row (pinned by `table_covers_every_spelling_the_cascade_handled`), and
//! the goldens did not move.

use super::commands::handler_is_empty;
use super::*;
use layout_rust_proto::{
    AuthParams, FetchResourceParams, FormEncType, NotificationsParams, ServerActionParams,
};
use Cmd::{
    Alert, AuthRefresh, AuthSignIn, AuthSignOut, AuthSwitchAccount, Back, Batch, Blur,
    CameraCapture, CameraPermission, CameraPick, CameraScan, ClipboardRead, ClipboardWrite,
    Confirm, Delayed, DialogShow, FetchResource, Focus, Forward, Haptic, HapticsImpact,
    HapticsNotification, HapticsSelection, HistoryGo, HistoryPush, HistoryReplace, HostFunction,
    InvalidateResources, LocationAssign, LocationReload, LocationReplace, Navigate,
    NotificationsRegister, NotificationsRequestPermission, NotificationsUnregister, Parallel,
    ScrollBy, ScrollIntoView, ScrollTo, Select, SerializeForm, ServerAction, SetInterval,
    SetLocale, SetTimeout, Share,
};
use OptKind::{Bool, Custom, Enum, Number, NumberOrExpr, Text, TextOrExpr};

/// A native command a callee path spells. The variants are the arms of the
/// cascade the table replaced, one per command shape; the spellings that
/// share a shape (`Aether.back`, `history.back`, `window.history.back`)
/// share a variant.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Cmd {
    /// `batch(fn)`: the handler's statements as one transactional command.
    Batch,
    /// `serverAction(url, params?, options?)`, and the runtime's lower-level
    /// `dispatchAction(url, params?, applyStateUpdate?, applyRangePatch?,
    /// options?)`.
    ServerAction { dispatch: bool },
    /// `fetchResource(id, url | force | { url, force }, force?)`.
    FetchResource,
    /// `invalidateResources("posts*")`.
    InvalidateResources,
    /// `delayed(ms, handler)`.
    Delayed,
    /// `setTimeout(handler, ms)`: the same command, the arguments the other
    /// way round.
    SetTimeout,
    /// `setInterval(handler, ms)`: an anonymous repeating timer.
    SetInterval,
    /// `parallel(a, b, ...)`, `parallel([a, b])`, `Promise.all([a, b])`.
    Parallel,
    /// `serializeForm(form?, target?, stateKey?)`.
    SerializeForm,
    /// `history.go(delta)`.
    HistoryGo,
    /// `history.back()`, `router.back()`.
    Back,
    /// `history.forward()`.
    Forward,
    /// `history.pushState(state, title, url)`.
    HistoryPush,
    /// `history.replaceState(state, title, url)`.
    HistoryReplace,
    /// `location.reload()`: the current screen again, replacing the entry.
    LocationReload,
    /// `location.assign(url)`.
    LocationAssign,
    /// `location.replace(url)`.
    LocationReplace,
    /// `navigate(to, options?)`, `router.push` / `replace` / `goto`.
    Navigate,
    /// `i18n.changeLanguage(tag)`, `Aether.setLocale(tag)`.
    SetLocale,
    /// `focus(target, options?)`.
    Focus,
    /// `select(target, options?)`: a focus that selects all.
    Select,
    /// `blur(target)`.
    Blur,
    /// `scrollIntoView(target, options?)`.
    ScrollIntoView,
    /// `scrollTo({ top })`, `scrollTo(x, y)`, `scrollTo(ref, { top })`.
    ScrollTo,
    /// `scrollBy(..)`: the same shapes, relative.
    ScrollBy,
    /// Expo's `Haptics.impactAsync(style?)`.
    HapticsImpact,
    /// Expo's `Haptics.notificationAsync(type?)`.
    HapticsNotification,
    /// Expo's `Haptics.selectionAsync()`.
    HapticsSelection,
    /// `Aether.haptics(pattern | ms | { pattern, durationMs, intensity })`,
    /// `navigator.vibrate(ms)`.
    Haptic,
    /// `clipboard.writeText(text)`.
    ClipboardWrite,
    /// `clipboard.readText(stateKey | options, binding | options)`.
    ClipboardRead,
    /// `share(url | { title, text, url, dialogTitle })`.
    Share,
    /// `camera.scanQrCode(stateKey | options)`.
    CameraScan,
    /// `camera.capturePhoto(..)`.
    CameraCapture,
    /// `camera.pickImage(..)`.
    CameraPick,
    /// `camera.requestPermission(..)`, and the request function of
    /// `useCameraPermissions()`.
    CameraPermission,
    /// `alert(text)`, `alert(title, message, buttons?)`, `alert({ .. })`.
    Alert,
    /// `confirm(message, options?)`.
    Confirm,
    /// `dialog.show(handle | options, options?)`.
    DialogShow,
    /// `Aether.host(id, args?)`: a function the host app registered under `id`.
    HostFunction,
    /// `Aether.auth.signIn(options?)`, `signIn(options?)` from `useAuth()`.
    AuthSignIn,
    /// `Aether.auth.signOut(options?)`, `signOut(options?)` from `useAuth()`.
    AuthSignOut,
    /// `Aether.auth.switchAccount(accountId | options, options?)`, `switchAccount(...)` from
    /// `useAuth()`.
    AuthSwitchAccount,
    /// `Aether.auth.refresh(options?)`, `refresh(options?)` from `useAuth()`.
    AuthRefresh,
    /// `Aether.notifications.requestPermission(options?)`,
    /// `notifications.requestPermission(options?)`.
    NotificationsRequestPermission,
    /// `Aether.notifications.register(options?)`, `notifications.register(options?)`.
    NotificationsRegister,
    /// `Aether.notifications.unregister(options?)`, `notifications.unregister(options?)`.
    NotificationsUnregister,
}

/// The groups of the cascade the table replaced, in the order its arms ran.
/// `lower_call_command` runs one turn at a time, with the symbol-table
/// spellings between the turns where the cascade had them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Turn {
    /// `batch`, `serverAction`, `dispatchAction`: before the `refetch`
    /// binding is looked at.
    Combinators,
    /// Resources, delays, forms, history and route navigation: before a
    /// router's own name is.
    Named,
    /// Focus, selection, blur and scrolling of a target node.
    Targets,
    /// Haptics, clipboard, share and camera: before the camera-permission
    /// binding is looked at.
    Platform,
    /// `alert`, `confirm`, `dialog.show`.
    Dialogs,
}

impl Cmd {
    /// The group of the cascade this command's arm ran in.
    pub(super) fn turn(self) -> Turn {
        match self {
            Batch | ServerAction { .. } => Turn::Combinators,
            FetchResource | InvalidateResources | Delayed | SetTimeout | SetInterval | Parallel
            | SerializeForm | HistoryGo | Back | Forward | HistoryPush | HistoryReplace
            | LocationReload | LocationAssign | LocationReplace | Navigate | SetLocale => {
                Turn::Named
            }
            Focus | Select | Blur | ScrollIntoView | ScrollTo | ScrollBy => Turn::Targets,
            HapticsImpact
            | HapticsNotification
            | HapticsSelection
            | Haptic
            | ClipboardWrite
            | ClipboardRead
            | Share
            | CameraScan
            | CameraCapture
            | CameraPick
            | CameraPermission
            | HostFunction
            | AuthSignIn
            | AuthSignOut
            | AuthSwitchAccount
            | AuthRefresh
            | NotificationsRequestPermission
            | NotificationsRegister
            | NotificationsUnregister => Turn::Platform,
            Alert | Confirm | DialogShow => Turn::Dialogs,
        }
    }
}

/// The command `path` spells, if any: the callee path as `get_callee_path`
/// reads it, outermost name first.
pub(super) fn lookup(path: &[&str]) -> Option<Cmd> {
    COMMANDS.binary_search_by(|(row, _)| (*row).cmp(path)).ok().map(|i| COMMANDS[i].1)
}

/// Every callee spelling of a native command, in path order (the order
/// `<[&str] as Ord>` gives, which is what `lookup` searches by).
#[rustfmt::skip]
pub(super) static COMMANDS: &[(&[&str], Cmd)] = &[
    (&["Aether", "auth", "refresh"], AuthRefresh),
    (&["Aether", "auth", "signIn"], AuthSignIn),
    (&["Aether", "auth", "signOut"], AuthSignOut),
    (&["Aether", "auth", "switchAccount"], AuthSwitchAccount),
    (&["Aether", "back"], Back),
    (&["Aether", "batch"], Batch),
    (&["Aether", "batchedUpdates"], Batch),
    (&["Aether", "blur"], Blur),
    (&["Aether", "camera", "capture"], CameraCapture),
    (&["Aether", "camera", "capturePhoto"], CameraCapture),
    (&["Aether", "camera", "pick"], CameraPick),
    (&["Aether", "camera", "pickImage"], CameraPick),
    (&["Aether", "camera", "pickPhoto"], CameraPick),
    (&["Aether", "camera", "requestCameraPermissionsAsync"], CameraPermission),
    (&["Aether", "camera", "requestPermission"], CameraPermission),
    (&["Aether", "camera", "scan"], CameraScan),
    (&["Aether", "camera", "scanQrCode"], CameraScan),
    (&["Aether", "camera", "takePhoto"], CameraCapture),
    (&["Aether", "clipboard", "read"], ClipboardRead),
    (&["Aether", "clipboard", "readText"], ClipboardRead),
    (&["Aether", "clipboard", "write"], ClipboardWrite),
    (&["Aether", "clipboard", "writeText"], ClipboardWrite),
    (&["Aether", "delayed"], Delayed),
    (&["Aether", "dialog", "alert"], Alert),
    (&["Aether", "dialog", "confirm"], Confirm),
    (&["Aether", "dialog", "show"], DialogShow),
    (&["Aether", "dispatchAction"], ServerAction { dispatch: true }),
    (&["Aether", "fetchResource"], FetchResource),
    (&["Aether", "focus"], Focus),
    (&["Aether", "goto"], Navigate),
    (&["Aether", "haptic"], Haptic),
    (&["Aether", "haptics"], Haptic),
    (&["Aether", "host"], HostFunction),
    (&["Aether", "i18n", "changeLanguage"], SetLocale),
    (&["Aether", "invalidate"], InvalidateResources),
    (&["Aether", "invalidateResources"], InvalidateResources),
    (&["Aether", "invalidateTags"], InvalidateResources),
    (&["Aether", "navigate"], Navigate),
    (&["Aether", "notifications", "register"], NotificationsRegister),
    (&["Aether", "notifications", "requestPermission"], NotificationsRequestPermission),
    (&["Aether", "notifications", "unregister"], NotificationsUnregister),
    (&["Aether", "parallel"], Parallel),
    (&["Aether", "push"], Navigate),
    (&["Aether", "refetch"], FetchResource),
    (&["Aether", "refetchResource"], FetchResource),
    (&["Aether", "reload"], LocationReload),
    (&["Aether", "replace"], Navigate),
    (&["Aether", "revalidate"], InvalidateResources),
    (&["Aether", "scrollBy"], ScrollBy),
    (&["Aether", "scrollIntoView"], ScrollIntoView),
    (&["Aether", "scrollTo"], ScrollTo),
    (&["Aether", "select"], Select),
    (&["Aether", "serialize"], SerializeForm),
    (&["Aether", "serializeForm"], SerializeForm),
    (&["Aether", "serverAction"], ServerAction { dispatch: false }),
    (&["Aether", "setLocale"], SetLocale),
    (&["Aether", "share"], Share),
    (&["Alert", "alert"], Alert),
    (&["Camera", "requestCameraPermissionsAsync"], CameraPermission),
    (&["CameraView", "requestCameraPermissionsAsync"], CameraPermission),
    (&["Clipboard", "getString"], ClipboardRead),
    (&["Clipboard", "getStringAsync"], ClipboardRead),
    (&["Clipboard", "read"], ClipboardRead),
    (&["Clipboard", "readText"], ClipboardRead),
    (&["Clipboard", "setString"], ClipboardWrite),
    (&["Clipboard", "setStringAsync"], ClipboardWrite),
    (&["Clipboard", "write"], ClipboardWrite),
    (&["Clipboard", "writeText"], ClipboardWrite),
    (&["Haptics", "impactAsync"], HapticsImpact),
    (&["Haptics", "notificationAsync"], HapticsNotification),
    (&["Haptics", "selectionAsync"], HapticsSelection),
    (&["Promise", "all"], Parallel),
    (&["Promise", "allSettled"], Parallel),
    (&["alert"], Alert),
    (&["batch"], Batch),
    (&["batchedUpdates"], Batch),
    (&["blur"], Blur),
    (&["camera", "capture"], CameraCapture),
    (&["camera", "capturePhoto"], CameraCapture),
    (&["camera", "pick"], CameraPick),
    (&["camera", "pickImage"], CameraPick),
    (&["camera", "pickPhoto"], CameraPick),
    (&["camera", "requestCameraPermissionsAsync"], CameraPermission),
    (&["camera", "requestPermission"], CameraPermission),
    (&["camera", "scan"], CameraScan),
    (&["camera", "scanQrCode"], CameraScan),
    (&["camera", "takePhoto"], CameraCapture),
    (&["changeLanguage"], SetLocale),
    (&["clipboard", "read"], ClipboardRead),
    (&["clipboard", "readText"], ClipboardRead),
    (&["clipboard", "write"], ClipboardWrite),
    (&["clipboard", "writeText"], ClipboardWrite),
    (&["confirm"], Confirm),
    (&["delayed"], Delayed),
    (&["dialog", "alert"], Alert),
    (&["dialog", "confirm"], Confirm),
    (&["dialog", "show"], DialogShow),
    (&["dispatchAction"], ServerAction { dispatch: true }),
    (&["fetchResource"], FetchResource),
    (&["focus"], Focus),
    (&["getString"], ClipboardRead),
    (&["getStringAsync"], ClipboardRead),
    (&["goto"], Navigate),
    (&["haptic"], Haptic),
    (&["history", "back"], Back),
    (&["history", "forward"], Forward),
    (&["history", "go"], HistoryGo),
    (&["history", "pushState"], HistoryPush),
    (&["history", "replaceState"], HistoryReplace),
    (&["i18n", "changeLanguage"], SetLocale),
    (&["i18next", "changeLanguage"], SetLocale),
    (&["impactAsync"], HapticsImpact),
    (&["invalidate"], InvalidateResources),
    (&["invalidateResources"], InvalidateResources),
    (&["invalidateTags"], InvalidateResources),
    (&["location", "assign"], LocationAssign),
    (&["location", "reload"], LocationReload),
    (&["location", "replace"], LocationReplace),
    (&["navigate"], Navigate),
    (&["navigation", "back"], Back),
    (&["navigation", "goto"], Navigate),
    (&["navigation", "navigate"], Navigate),
    (&["navigation", "push"], Navigate),
    (&["navigation", "reload"], LocationReload),
    (&["navigation", "replace"], Navigate),
    (&["navigator", "clipboard", "read"], ClipboardRead),
    (&["navigator", "clipboard", "readText"], ClipboardRead),
    (&["navigator", "clipboard", "write"], ClipboardWrite),
    (&["navigator", "clipboard", "writeText"], ClipboardWrite),
    (&["navigator", "share"], Share),
    (&["navigator", "vibrate"], Haptic),
    (&["notificationAsync"], HapticsNotification),
    (&["notifications", "register"], NotificationsRegister),
    (&["notifications", "requestPermission"], NotificationsRequestPermission),
    (&["notifications", "unregister"], NotificationsUnregister),
    (&["parallel"], Parallel),
    (&["refetch"], FetchResource),
    (&["refetchResource"], FetchResource),
    (&["reload"], LocationReload),
    (&["requestCameraPermissionsAsync"], CameraPermission),
    (&["revalidate"], InvalidateResources),
    (&["router", "back"], Back),
    (&["router", "goto"], Navigate),
    (&["router", "navigate"], Navigate),
    (&["router", "push"], Navigate),
    (&["router", "reload"], LocationReload),
    (&["router", "replace"], Navigate),
    (&["scrollBy"], ScrollBy),
    (&["scrollIntoView"], ScrollIntoView),
    (&["scrollTo"], ScrollTo),
    (&["select"], Select),
    (&["selectionAsync"], HapticsSelection),
    (&["serialize"], SerializeForm),
    (&["serializeForm"], SerializeForm),
    (&["serverAction"], ServerAction { dispatch: false }),
    (&["setInterval"], SetInterval),
    (&["setLocale"], SetLocale),
    (&["setString"], ClipboardWrite),
    (&["setStringAsync"], ClipboardWrite),
    (&["setTimeout"], SetTimeout),
    (&["share"], Share),
    (&["window", "alert"], Alert),
    (&["window", "assign"], LocationAssign),
    (&["window", "back"], Back),
    (&["window", "confirm"], Confirm),
    (&["window", "forward"], Forward),
    (&["window", "go"], HistoryGo),
    (&["window", "history", "back"], Back),
    (&["window", "history", "forward"], Forward),
    (&["window", "history", "go"], HistoryGo),
    (&["window", "history", "pushState"], HistoryPush),
    (&["window", "history", "replaceState"], HistoryReplace),
    (&["window", "location", "assign"], LocationAssign),
    (&["window", "location", "reload"], LocationReload),
    (&["window", "location", "replace"], LocationReplace),
    (&["window", "pushState"], HistoryPush),
    (&["window", "reload"], LocationReload),
    (&["window", "replace"], LocationReplace),
    (&["window", "replaceState"], HistoryReplace),
    (&["window", "setInterval"], SetInterval),
    (&["window", "setTimeout"], SetTimeout),
];

// ---------------------------------------------------------------------------
// Options objects.
// ---------------------------------------------------------------------------

/// The options object of a native command, as `apply_options` walks it.
/// `P` is the params message the options are written into (`ShareParams`,
/// `NavigateParams`; the one `bool` of `focus`).
pub(super) struct Options<P: 'static> {
    /// The command as the findings name it: "`serverAction` accepts ...".
    pub command: &'static str,
    /// The accepted names as `AE2105` lists them ("the options are `url`
    /// and `force`").
    pub accepted: &'static str,
    /// Options the command's runtime or platform API takes that the wire
    /// has no field for yet: `AE2104` and the script tier, not a typo.
    pub uncarried: &'static [&'static str],
    pub rows: &'static [OptRow<P>],
}

/// One option: its spellings, the label the findings give its value ("The
/// share title"), and what reads it.
pub(super) struct OptRow<P: 'static> {
    pub names: &'static [&'static str],
    pub field: &'static str,
    pub kind: OptKind<P>,
}

/// How an option's value is read. Every kind but `Custom` reads through
/// `extract_static_or_refuse`'s family in `commands.rs` (`static_command_*`):
/// a value the runtime has to compute is `AE2104`, a static value outside
/// the kind `AE2105`.
pub(super) enum OptKind<P: 'static> {
    /// A static string.
    Text(fn(&mut P, &str)),
    /// A static string, or a CEL expression when computed at runtime.
    TextOrExpr(fn(&mut P, &str), fn(&mut P, ProtoExpr)),
    /// A static `true`/`false`.
    Bool(fn(&mut P, bool)),
    /// A static number; the write narrows it to the field's width.
    Number(fn(&mut P, f64)),
    /// A static number, or a CEL expression when computed at runtime.
    NumberOrExpr(fn(&mut P, f64), fn(&mut P, ProtoExpr)),
    /// One word of a vocabulary.
    Enum(&'static OptVocab<P>),
    /// An option with rules of its own; the function is in this file.
    Custom(OptFn<P>),
}

/// A [`OptKind::Custom`] reader: the compiler (for the static readers and
/// the refusals), the params, the value as written, and where it was found.
pub(super) type OptFn<P> =
    for<'a> fn(&mut Lowerer<'a>, &mut P, &'a Expression<'a>, OptSite<'_>) -> Option<()>;

/// What a custom reader is told about the option it reads.
#[derive(Clone, Copy)]
pub(super) struct OptSite<'k> {
    pub command: &'static str,
    pub key: &'k str,
    pub field: &'static str,
}

/// The vocabulary of an enumerated option: each accepted spelling group with
/// the write it means, and the text `AE2105` says it with.
pub(super) struct OptVocab<P: 'static> {
    /// What the finding says the value is not ("a camera facing").
    pub what: &'static str,
    /// The accepted words as the finding lists them ("use front (user),
    /// back (environment) or default").
    pub accepted: &'static str,
    /// Whether the value is trimmed and matched ASCII case-insensitively.
    pub fold_case: bool,
    pub words: &'static [(&'static [&'static str], fn(&mut P))],
}

impl<P> OptVocab<P> {
    /// The write `value` means, or `None` for a word outside the vocabulary.
    pub fn write_for(&self, value: &str) -> Option<fn(&mut P)> {
        self.words
            .iter()
            .find(|(spellings, _)| {
                spellings.iter().any(|w| {
                    if self.fold_case {
                        w.eq_ignore_ascii_case(value.trim())
                    } else {
                        *w == value
                    }
                })
            })
            .map(|(_, write)| *write)
    }
}

// The accepted names of each command's options as `AE2105` lists them
// (`apply_options` in `commands.rs`), and the options each command's
// runtime or platform API takes that the wire has no field for yet, which
// are `AE2104` rather than a typo. Each `Options` below carries its own.
const SERVER_ACTION_OPTIONS: &str = "the options are `targetStateKey`, `targetBinding`, `errorStateKey`, `encType`, `optimisticState`, `rollbackOnError`, `rollbackId`, `onSuccess` and `onError`";

const SERVER_ACTION_UNCARRIED: &[&str] = &["invalidateTags"];

const FETCH_RESOURCE_OPTIONS: &str = "the options are `url` and `force`";

const FETCH_RESOURCE_UNCARRIED: &[&str] = &[
    "id",
    "staleTimeMs",
    "revalidateOnFocus",
    "loadingKey",
    "errorKey",
    "tags",
    "enabled",
    "appendKey",
    "cursorKey",
    "pageSize",
    "maxRetries",
    "retryBackoffMs",
    "persistMode",
];

const SERIALIZE_FORM_OPTIONS: &str =
    "the options are `formNodeId`, `targetBinding` and `targetStateKey`";

const NAVIGATE_OPTIONS: &str = "the options are `replace`, `prefetch` and `transition`";

const NAVIGATE_UNCARRIED: &[&str] = &[
    "scroll",
    "state",
    "relative",
    "preventScrollReset",
    "shallow",
    "locale",
    "viewTransition",
    "flushSync",
    "params",
    "query",
    "hash",
];

const FOCUS_OPTIONS: &str = "the options are `selectAll` and `preventScroll`";

const SCROLL_INTO_VIEW_OPTIONS: &str = "the options are `behavior`, `block` and `inline`";

const SCROLL_INTO_VIEW_UNCARRIED: &[&str] = &["container"];

const SCROLL_OPTIONS: &str = "the options are `x`/`left` and `y`/`top` (`deltaX`/`deltaY` for `scrollBy`), `animated` and `behavior`";

const HAPTIC_OPTIONS: &str = "the options are `pattern`, `durationMs` and `intensity`";

const CLIPBOARD_READ_OPTIONS: &str = "the options are `targetStateKey` and `targetBinding`";

const DIALOG_OPTIONS: &str = "the options are `title`, `message`, `confirmLabel`, `cancelLabel`, `onConfirm`, `onCancel` (`onDismiss`), `buttons`, `targetStateKey`, `targetBinding`, `targetNodeId`, `modal` and `open`";

const DIALOG_UNCARRIED: &[&str] =
    &["actions", "cancelable", "onClose", "userInterfaceStyle", "icon"];

const SHARE_OPTIONS: &str =
    "the options are `title`, `text` (`message`), `url`, `dialogTitle` and `files`";

const SHARE_UNCARRIED: &[&str] = &[];

const CAMERA_OPTIONS: &str =
    "the options are `targetStateKey`, `targetBinding`, `facing`, `quality` and `allowEditing`";

const CAMERA_UNCARRIED: &[&str] = &[
    "mediaTypes",
    "aspect",
    "base64",
    "exif",
    "videoMaxDuration",
    "selectionLimit",
    "allowsMultipleSelection",
    "cameraType",
    "videoQuality",
    "orderedSelection",
    "preferredAssetRepresentationMode",
    "legacy",
];

/// `{ pattern | type, durationMs | duration, intensity }` of a haptic.
#[rustfmt::skip]
pub(super) static HAPTIC: Options<HapticParams> = Options {
    command: "haptics",
    accepted: HAPTIC_OPTIONS,
    uncarried: &[],
    rows: &[
        OptRow { names: &["pattern", "type"], field: "The haptic pattern", kind: Custom(haptic_pattern) },
        OptRow { names: &["durationMs", "duration"], field: "The haptic duration", kind: Number(|hp, n| hp.set_duration_ms(n as i32)) },
        OptRow { names: &["intensity"], field: "The haptic intensity", kind: Number(|hp, n| hp.set_intensity(n as f32)) },
    ],
};

/// `{ targetStateKey, targetBinding }` of a clipboard read.
#[rustfmt::skip]
pub(super) static CLIPBOARD_READ: Options<ClipboardParams> = Options {
    command: "clipboard.readText",
    accepted: CLIPBOARD_READ_OPTIONS,
    uncarried: &[],
    rows: &[
        OptRow {
            names: &["targetStateKey", "target_state_key"],
            field: "The state key the clipboard is read into",
            kind: Text(|cp, key| cp.set_target_state_key(key)),
        },
        OptRow {
            names: &["targetBinding", "target_binding"],
            field: "The binding the clipboard is read into",
            kind: Text(|cp, binding| cp.set_target_binding(binding)),
        },
    ],
};

/// `{ title, message, confirmLabel, cancelLabel, onConfirm, onCancel |
/// onDismiss, buttons, targetStateKey, targetBinding, targetNodeId, modal,
/// open }` of an alert, a confirm or a `dialog.show` (the button rows are in
/// `dialog.rs`). React Native's `cancelable` is a real option with no wire
/// form: whether a dialog can be dismissed is the platform's.
#[rustfmt::skip]
pub(super) static DIALOG: Options<DialogParams> = Options {
    command: "dialog",
    accepted: DIALOG_OPTIONS,
    uncarried: DIALOG_UNCARRIED,
    rows: &[
        OptRow {
            names: &["title"],
            field: "The dialog title",
            kind: TextOrExpr(
                |dp, title| {
                    dp.clear_title_expr();
                    dp.set_title(title);
                },
                |dp, expr| {
                    dp.set_title("");
                    dp.set_title_expr(expr);
                },
            ),
        },
        OptRow {
            names: &["message"],
            field: "The dialog message",
            kind: TextOrExpr(
                |dp, message| {
                    dp.clear_message_expr();
                    dp.set_message(message);
                },
                |dp, expr| {
                    dp.set_message("");
                    dp.set_message_expr(expr);
                },
            ),
        },
        OptRow { names: &["confirmLabel"], field: "The confirm button label", kind: Text(|dp, label| dp.set_confirm_label(label)) },
        OptRow { names: &["cancelLabel"], field: "The cancel button label", kind: Text(|dp, label| dp.set_cancel_label(label)) },
        OptRow { names: &["onConfirm"], field: "The `onConfirm` handler", kind: Custom(super::dialog::dialog_hook) },
        OptRow { names: &["onCancel", "onDismiss"], field: "The `onCancel` handler", kind: Custom(super::dialog::dialog_hook) },
        OptRow { names: &["buttons"], field: "The dialog buttons", kind: Custom(super::dialog::dialog_buttons) },
        OptRow {
            names: &["targetStateKey", "target_state_key"],
            field: "The state key the dialog result is stored in",
            kind: Text(|dp, key| dp.set_target_state_key(key)),
        },
        OptRow {
            names: &["targetBinding", "target_binding"],
            field: "The binding the dialog result is stored in",
            kind: Text(|dp, binding| dp.set_target_binding(binding)),
        },
        OptRow {
            names: &["targetNodeId", "target_node_id", "targetId"],
            field: "The dialog's target node id",
            kind: Text(|dp, id| dp.set_target_node_id(id)),
        },
        OptRow { names: &["modal"], field: "The dialog's modal flag", kind: Bool(|dp, modal| dp.set_modal(modal)) },
        OptRow { names: &["open"], field: "The dialog's open flag", kind: Bool(|dp, open| dp.set_open(open)) },
    ],
};

/// `animated: true`, `smooth: true` and the CSS `behavior` words all say
/// the same thing to a `scrollTo`/`scrollBy`.
#[rustfmt::skip]
static SCROLL_ANIMATED: OptVocab<ScrollNodeParams> = OptVocab {
    what: "a scroll animation flag",
    accepted: "use `true`/`false`, or smooth, instant or auto",
    fold_case: true,
    words: &[(&["true", "smooth"], |snp| snp.set_animated(true)), (&["false", "instant", "auto"], |snp| snp.set_animated(false))],
};

/// `{ x | left, y | top, animated | smooth | behavior }` of a `scrollTo`,
/// shared by the bare `scrollTo(ref, {...})` and the member
/// `window.scrollTo({...})` / `ref.current.scrollTo({...})` spellings so
/// both accept the same keys and signs.
#[rustfmt::skip]
pub(super) static SCROLL_TO: Options<ScrollNodeParams> = Options {
    command: "scrollTo",
    accepted: SCROLL_OPTIONS,
    uncarried: &[],
    rows: &[
        OptRow { names: &["x", "left", "deltaX", "delta_x"], field: "The scroll x offset", kind: NumberOrExpr(|snp, v| snp.set_x(v as f32), |snp, e| snp.set_x_expr(e)) },
        OptRow { names: &["y", "top", "deltaY", "delta_y"], field: "The scroll y offset", kind: NumberOrExpr(|snp, v| snp.set_y(v as f32), |snp, e| snp.set_y_expr(e)) },
        OptRow { names: &["animated", "smooth", "behavior"], field: "The scroll animation flag", kind: Enum(&SCROLL_ANIMATED) },
    ],
};

/// [`SCROLL_TO`]'s keys as a `scrollBy` reads them: deltas.
#[rustfmt::skip]
pub(super) static SCROLL_BY: Options<ScrollNodeParams> = Options {
    command: "scrollBy",
    accepted: SCROLL_OPTIONS,
    uncarried: &[],
    rows: &[
        OptRow { names: &["x", "left", "deltaX", "delta_x"], field: "The scroll x offset", kind: NumberOrExpr(|snp, v| snp.set_delta_x(v as f32), |snp, e| snp.set_x_expr(e)) },
        OptRow { names: &["y", "top", "deltaY", "delta_y"], field: "The scroll y offset", kind: NumberOrExpr(|snp, v| snp.set_delta_y(v as f32), |snp, e| snp.set_y_expr(e)) },
        OptRow { names: &["animated", "smooth", "behavior"], field: "The scroll animation flag", kind: Enum(&SCROLL_ANIMATED) },
    ],
};

/// The scroll options table for a `scrollTo` (`relative` false) or a
/// `scrollBy`.
pub(super) fn scroll_options(relative: bool) -> &'static Options<ScrollNodeParams> {
    if relative {
        &SCROLL_BY
    } else {
        &SCROLL_TO
    }
}

#[rustfmt::skip]
static SCROLL_BEHAVIOR: OptVocab<ScrollIntoViewParams> = OptVocab {
    what: "a scroll behavior",
    accepted: "use smooth, instant or auto",
    fold_case: false,
    words: &[(&["smooth"], |siv| siv.set_animated(true)), (&["instant", "auto"], |siv| siv.set_animated(false))],
};

/// The block alignment travels as the word itself.
#[rustfmt::skip]
static BLOCK_ALIGNMENT: OptVocab<ScrollIntoViewParams> = OptVocab {
    what: "a block alignment",
    accepted: "use start, center, end or nearest",
    fold_case: false,
    words: &[
        (&["start"], |siv| siv.set_align_block("start")),
        (&["center"], |siv| siv.set_align_block("center")),
        (&["end"], |siv| siv.set_align_block("end")),
        (&["nearest"], |siv| siv.set_align_block("nearest")),
    ],
};

/// `{ behavior, block, inline }` of a `scrollIntoView`. The wire aligns the
/// block axis only; `inline: "nearest"` is the DOM default, so only another
/// value asks for what it cannot carry. The DOM's boolean form is read by
/// `apply_scroll_into_view_options` before the table is reached.
#[rustfmt::skip]
pub(super) static SCROLL_INTO_VIEW: Options<ScrollIntoViewParams> = Options {
    command: "scrollIntoView",
    accepted: SCROLL_INTO_VIEW_OPTIONS,
    uncarried: SCROLL_INTO_VIEW_UNCARRIED,
    rows: &[
        OptRow { names: &["behavior"], field: "The scroll behavior", kind: Enum(&SCROLL_BEHAVIOR) },
        OptRow { names: &["block"], field: "The block alignment", kind: Enum(&BLOCK_ALIGNMENT) },
        OptRow { names: &["inline"], field: "The inline alignment", kind: Custom(inline_alignment) },
    ],
};

/// The options of `focus(target, { selectAll })` and
/// `ref.current.focus({ preventScroll })`, written into the one `select_all`
/// flag. `preventScroll: true` (and `focusVisible`) asks for behaviour the
/// wire has no field for; `false` is the default and carries.
#[rustfmt::skip]
const FOCUS_ROWS: &[OptRow<bool>] = &[
    OptRow { names: &["selectAll"], field: "The selectAll flag", kind: Bool(|select_all, v| *select_all = v) },
    OptRow { names: &["preventScroll"], field: "The preventScroll flag", kind: Custom(uncarried_when_true) },
    OptRow { names: &["focusVisible"], field: "The focusVisible flag", kind: Custom(uncarried_when_true) },
];

#[rustfmt::skip]
pub(super) static FOCUS: Options<bool> = Options { command: "focus", accepted: FOCUS_OPTIONS, uncarried: &[], rows: FOCUS_ROWS };

/// [`FOCUS`] as `select(target, options)` names it.
#[rustfmt::skip]
pub(super) static SELECT: Options<bool> = Options { command: "select", accepted: FOCUS_OPTIONS, uncarried: &[], rows: FOCUS_ROWS };

/// Same vocabulary as the `prefetch` attribute; see the `PREFETCH`
/// vocabulary in `attr_table.rs` for why each alias is here.
#[rustfmt::skip]
static PREFETCH_STRATEGY: OptVocab<NavigateParams> = OptVocab {
    what: "a prefetch strategy",
    accepted: "use none, hover (intent) or viewport (eager, render)",
    fold_case: false,
    words: &[
        (&["none", "false"], |nav| nav.set_prefetch_strategy(PrefetchStrategy::None)),
        (&["hover", "intent"], |nav| nav.set_prefetch_strategy(PrefetchStrategy::Hover)),
        (&["viewport", "eager", "render", "true"], |nav| nav.set_prefetch_strategy(PrefetchStrategy::Viewport)),
    ],
};

#[rustfmt::skip]
static SCREEN_TRANSITION: OptVocab<NavigateParams> = OptVocab {
    what: "a screen transition",
    accepted: "use fade, slide-left, slide-right, zoom or none",
    fold_case: false,
    words: &[
        (&["fade"], |nav| nav.set_transition(ScreenTransition::Fade)),
        (&["slide-left"], |nav| nav.set_transition(ScreenTransition::SlideLeft)),
        (&["slide-right"], |nav| nav.set_transition(ScreenTransition::SlideRight)),
        (&["zoom"], |nav| nav.set_transition(ScreenTransition::Zoom)),
        (&["none"], |nav| nav.set_transition(ScreenTransition::None)),
    ],
};

/// `{ replace, prefetch, transition }` of a `navigate`/`router.push`. The
/// `prefetch` and `transition` vocabularies are the attribute's; a word
/// outside them is AE2105 (it used to be dropped, and the default taken).
/// React Router's `state`/`relative`/`preventScrollReset` and Next's
/// `scroll`/`shallow` are real options with no wire form.
#[rustfmt::skip]
pub(super) static NAVIGATE: Options<NavigateParams> = Options {
    command: "navigate",
    accepted: NAVIGATE_OPTIONS,
    uncarried: NAVIGATE_UNCARRIED,
    rows: &[
        OptRow { names: &[PROP_REPLACE], field: "The replace flag", kind: Bool(|nav, replace| nav.set_replace(replace)) },
        OptRow { names: &[PROP_PREFETCH], field: "The prefetch strategy", kind: Enum(&PREFETCH_STRATEGY) },
        OptRow { names: &["transition"], field: "The screen transition", kind: Enum(&SCREEN_TRANSITION) },
    ],
};

/// `{ title, text | message, url, dialogTitle, files }` of a share sheet
/// (`message` is React Native's name for the text).
#[rustfmt::skip]
pub(super) static SHARE: Options<ShareParams> = Options {
    command: "share",
    accepted: SHARE_OPTIONS,
    uncarried: SHARE_UNCARRIED,
    rows: &[
        OptRow { names: &["title"], field: "The share title", kind: TextOrExpr(|sp, title| sp.set_title(title), |sp, expr| sp.set_title_expr(expr)) },
        OptRow { names: &["text", "message"], field: "The share text", kind: TextOrExpr(|sp, text| sp.set_text(text), |sp, expr| sp.set_text_expr(expr)) },
        OptRow { names: &["url"], field: "The share URL", kind: TextOrExpr(|sp, url| sp.set_url(url), |sp, expr| sp.set_url_expr(expr)) },
        OptRow { names: &["dialogTitle", "dialog_title"], field: "The share dialog title", kind: TextOrExpr(|sp, title| sp.set_dialog_title(title), |sp, expr| sp.set_dialog_title_expr(expr)) },
        OptRow { names: &["files"], field: "The share files", kind: Custom(super::dialog::share_files) },
    ],
};

#[rustfmt::skip]
static CAMERA_FACING: OptVocab<CameraParams> = OptVocab {
    what: "a camera facing",
    accepted: "use front (user), back (environment) or default",
    fold_case: true,
    words: &[
        (&["front", "user"], |cp| cp.set_facing(CameraFacing::Front)),
        (&["back", "environment"], |cp| cp.set_facing(CameraFacing::Back)),
        (&["default"], |cp| cp.set_facing(CameraFacing::Default)),
    ],
};

/// `{ targetStateKey, targetBinding, facing, quality, allowEditing }` of a
/// camera command; Expo's `allowsEditing` is the same flag, and its
/// `mediaTypes`/`aspect`/`base64`/... are real options with no wire form.
#[rustfmt::skip]
pub(super) static CAMERA: Options<CameraParams> = Options {
    command: "camera",
    accepted: CAMERA_OPTIONS,
    uncarried: CAMERA_UNCARRIED,
    rows: &[
        OptRow {
            names: &["targetStateKey", "target_state_key"],
            field: "The state key the camera result is stored in",
            kind: Text(|cp, key| cp.set_target_state_key(key)),
        },
        OptRow {
            names: &["targetBinding", "target_binding"],
            field: "The binding the camera result is stored in",
            kind: Text(|cp, binding| cp.set_target_binding(binding)),
        },
        OptRow {
            names: &["errorStateKey", "error_state_key", "errorKey"],
            field: "The state key the camera error is stored in",
            kind: Text(|cp, key| cp.set_error_state_key(key)),
        },
        OptRow { names: &["facing"], field: "The camera facing", kind: Enum(&CAMERA_FACING) },
        OptRow { names: &["quality"], field: "The camera quality", kind: Number(|cp, q| cp.set_quality(q as f32)) },
        OptRow {
            names: &["allowEditing", "allow_editing", "allowsEditing"],
            field: "The camera's allowEditing option",
            kind: Bool(|cp, allow| cp.set_allow_editing(allow)),
        },
    ],
};

#[rustfmt::skip]
static SERVER_ACTION_ENC_TYPE: OptVocab<ServerActionParams> = OptVocab {
    what: "a form encoding type",
    accepted: "use application/json (json), application/x-www-form-urlencoded (urlencoded), multipart/form-data (multipart) or text/plain",
    fold_case: true,
    words: &[
        (&["application/json", "json"], |sap| sap.set_enc_type(FormEncType::Json)),
        (&["application/x-www-form-urlencoded", "urlencoded"], |sap| sap.set_enc_type(FormEncType::UrlEncoded)),
        (&["multipart/form-data", "multipart"], |sap| sap.set_enc_type(FormEncType::Multipart)),
        (&["text/plain", "text"], |sap| sap.set_enc_type(FormEncType::TextPlain)),
    ],
};

/// The options of a server action; `serverAction` and `dispatchAction` take
/// the same ones and differ only in how the findings name the command.
#[rustfmt::skip]
const SERVER_ACTION_ROWS: &[OptRow<ServerActionParams>] = &[
    OptRow {
        names: &["targetStateKey", "targetKey"],
        field: "The state key the response is stored in",
        kind: Text(|sap, key| sap.set_target_state_key(key)),
    },
    OptRow {
        names: &["targetBinding"],
        field: "The binding the response is stored in",
        kind: Text(|sap, binding| sap.set_target_binding(binding)),
    },
    OptRow {
        names: &["errorStateKey", "errorKey"],
        field: "The state key the error is stored in",
        kind: Text(|sap, key| sap.set_error_state_key(key)),
    },
    OptRow {
        names: &["encType", "enctype"],
        field: "The request encoding type",
        kind: Enum(&SERVER_ACTION_ENC_TYPE),
    },
    OptRow { names: &["rollbackOnError"], field: "The rollbackOnError flag", kind: Bool(|sap, b| sap.set_rollback_on_error(b)) },
    OptRow { names: &["rollbackId"], field: "The rollback id", kind: Text(|sap, id| sap.set_rollback_id(id)) },
    OptRow { names: &["optimisticState"], field: "The optimistic state", kind: Custom(optimistic_state) },
    OptRow { names: &["onSuccess"], field: "The `onSuccess` handler", kind: Custom(server_action_hook) },
    OptRow { names: &["onError"], field: "The `onError` handler", kind: Custom(server_action_hook) },
];

#[rustfmt::skip]
pub(super) static SERVER_ACTION: Options<ServerActionParams> =
    Options { command: "serverAction", accepted: SERVER_ACTION_OPTIONS, uncarried: SERVER_ACTION_UNCARRIED, rows: SERVER_ACTION_ROWS };

/// [`SERVER_ACTION`] as `dispatchAction` names it.
#[rustfmt::skip]
pub(super) static DISPATCH_ACTION: Options<ServerActionParams> =
    Options { command: "dispatchAction", accepted: SERVER_ACTION_OPTIONS, uncarried: SERVER_ACTION_UNCARRIED, rows: SERVER_ACTION_ROWS };

/// The options table of a server action, by spelling.
pub(super) fn server_action_options(dispatch: bool) -> &'static Options<ServerActionParams> {
    if dispatch {
        &DISPATCH_ACTION
    } else {
        &SERVER_ACTION
    }
}

/// `{ url, force }` of a `fetchResource`. The runtime also takes a fetch
/// function and a whole resource spec, which no command carries (AE2104).
#[rustfmt::skip]
pub(super) static FETCH_RESOURCE: Options<FetchResourceParams> = Options {
    command: "fetchResource",
    accepted: FETCH_RESOURCE_OPTIONS,
    uncarried: FETCH_RESOURCE_UNCARRIED,
    rows: &[
        OptRow { names: &["url", "fetchUrl"], field: "The resource URL", kind: TextOrExpr(|frp, url| frp.set_url(url), |frp, expr| frp.set_url_expr(expr)) },
        OptRow { names: &["force", "forceRefetch"], field: "The force-refetch flag", kind: Bool(|frp, force| frp.set_force_refetch(force)) },
    ],
};

/// `{ formNodeId, targetBinding, targetStateKey }` of a `serializeForm`.
#[rustfmt::skip]
pub(super) static SERIALIZE_FORM: Options<SerializeFormParams> = Options {
    command: "serializeForm",
    accepted: SERIALIZE_FORM_OPTIONS,
    uncarried: &[],
    rows: &[
        OptRow {
            names: &["formNodeId", "form_node_id", "id", "formId"],
            field: "The form node id",
            kind: Text(|sfp, id| sfp.set_form_node_id(id)),
        },
        OptRow {
            names: &["targetBinding", "target_binding", "binding", "as"],
            field: "The binding the form is serialized into",
            kind: Text(|sfp, binding| sfp.set_target_binding(binding)),
        },
        OptRow {
            names: &["targetStateKey", "target_state_key", "target", "stateKey"],
            field: "The state key the form is serialized into",
            kind: Text(|sfp, key| sfp.set_target_state_key(key)),
        },
    ],
};

const AUTH_SIGN_IN_OPTIONS: &str = "use loginHint, onSuccess, or onError";
const AUTH_SWITCH_ACCOUNT_OPTIONS: &str = "use accountId, onSuccess, or onError";
const AUTH_CALLBACK_OPTIONS: &str = "use onSuccess or onError";

/// `{ loginHint, onSuccess, onError }` of `auth.signIn`.
#[rustfmt::skip]
pub(super) static AUTH_SIGN_IN: Options<AuthParams> = Options {
    command: "auth.signIn",
    accepted: AUTH_SIGN_IN_OPTIONS,
    uncarried: &[],
    rows: &[
        OptRow {
            names: &["loginHint", "login_hint", "hint"],
            field: "The login hint",
            kind: Text(|ap, hint| ap.set_login_hint(hint)),
        },
        OptRow { names: &["onSuccess"], field: "The `onSuccess` handler", kind: Custom(auth_hook) },
        OptRow { names: &["onError"], field: "The `onError` handler", kind: Custom(auth_hook) },
    ],
};

/// `{ accountId, onSuccess, onError }` of `auth.switchAccount`.
#[rustfmt::skip]
pub(super) static AUTH_SWITCH_ACCOUNT: Options<AuthParams> = Options {
    command: "auth.switchAccount",
    accepted: AUTH_SWITCH_ACCOUNT_OPTIONS,
    uncarried: &[],
    rows: &[
        OptRow {
            names: &["accountId", "account_id", "id"],
            field: "The account id",
            kind: TextOrExpr(
                |ap, id| ap.set_account_id(id),
                |ap, expr| ap.set_account_id_expr(expr),
            ),
        },
        OptRow { names: &["onSuccess"], field: "The `onSuccess` handler", kind: Custom(auth_hook) },
        OptRow { names: &["onError"], field: "The `onError` handler", kind: Custom(auth_hook) },
    ],
};

/// `{ onSuccess, onError }` of `auth.signOut`.
#[rustfmt::skip]
pub(super) static AUTH_SIGN_OUT: Options<AuthParams> = Options {
    command: "auth.signOut",
    accepted: AUTH_CALLBACK_OPTIONS,
    uncarried: &[],
    rows: &[
        OptRow { names: &["onSuccess"], field: "The `onSuccess` handler", kind: Custom(auth_hook) },
        OptRow { names: &["onError"], field: "The `onError` handler", kind: Custom(auth_hook) },
    ],
};

/// `{ onSuccess, onError }` of `auth.refresh`.
#[rustfmt::skip]
pub(super) static AUTH_REFRESH: Options<AuthParams> = Options {
    command: "auth.refresh",
    accepted: AUTH_CALLBACK_OPTIONS,
    uncarried: &[],
    rows: &[
        OptRow { names: &["onSuccess"], field: "The `onSuccess` handler", kind: Custom(auth_hook) },
        OptRow { names: &["onError"], field: "The `onError` handler", kind: Custom(auth_hook) },
    ],
};

/// `{ onSuccess, onError }` of `notifications.requestPermission`.
#[rustfmt::skip]
pub(super) static NOTIFICATIONS_REQUEST_PERMISSION: Options<NotificationsParams> = Options {
    command: "notifications.requestPermission",
    accepted: AUTH_CALLBACK_OPTIONS,
    uncarried: &[],
    rows: &[
        OptRow { names: &["onSuccess"], field: "The `onSuccess` handler", kind: Custom(notifications_hook) },
        OptRow { names: &["onError"], field: "The `onError` handler", kind: Custom(notifications_hook) },
    ],
};

/// `{ onSuccess, onError }` of `notifications.register`.
#[rustfmt::skip]
pub(super) static NOTIFICATIONS_REGISTER: Options<NotificationsParams> = Options {
    command: "notifications.register",
    accepted: AUTH_CALLBACK_OPTIONS,
    uncarried: &[],
    rows: &[
        OptRow { names: &["onSuccess"], field: "The `onSuccess` handler", kind: Custom(notifications_hook) },
        OptRow { names: &["onError"], field: "The `onError` handler", kind: Custom(notifications_hook) },
    ],
};

/// `{ onSuccess, onError }` of `notifications.unregister`.
#[rustfmt::skip]
pub(super) static NOTIFICATIONS_UNREGISTER: Options<NotificationsParams> = Options {
    command: "notifications.unregister",
    accepted: AUTH_CALLBACK_OPTIONS,
    uncarried: &[],
    rows: &[
        OptRow { names: &["onSuccess"], field: "The `onSuccess` handler", kind: Custom(notifications_hook) },
        OptRow { names: &["onError"], field: "The `onError` handler", kind: Custom(notifications_hook) },
    ],
};

// ---------------------------------------------------------------------------
// Custom readers.
// ---------------------------------------------------------------------------

/// `pattern`/`type` of a haptic: a name, an Expo member spelling, or one of
/// `haptic_pattern_from`'s refusals.
fn haptic_pattern<'a>(
    this: &mut Lowerer<'a>,
    hp: &mut HapticParams,
    value: &'a Expression<'a>,
    _: OptSite<'_>,
) -> Option<()> {
    hp.set_pattern(this.haptic_pattern_from(value)?);
    Some(())
}

/// `inline` of a `scrollIntoView`: only the DOM default, `nearest`, carries.
fn inline_alignment<'a>(
    this: &mut Lowerer<'a>,
    _: &mut ScrollIntoViewParams,
    value: &'a Expression<'a>,
    site: OptSite<'_>,
) -> Option<()> {
    let text = this.static_command_text_or_refuse(value, site.field)?;
    if text != "nearest" {
        return this.refuse_uncarried_command_option(value.span(), site.command, site.key);
    }
    Some(())
}

/// A flag whose `true` asks for behaviour the wire has no field for
/// (`preventScroll`, `focusVisible`); `false` is the default and carries.
fn uncarried_when_true<'a>(
    this: &mut Lowerer<'a>,
    _: &mut bool,
    value: &'a Expression<'a>,
    site: OptSite<'_>,
) -> Option<()> {
    if this.static_command_bool_or_refuse(value, site.field)? {
        return this.refuse_uncarried_command_option(value.span(), site.command, site.key);
    }
    Some(())
}

/// `optimisticState`: state is state, so the optimistic value travels as
/// the CEL that computes it, like a setter's argument.
fn optimistic_state<'a>(
    this: &mut Lowerer<'a>,
    sap: &mut ServerActionParams,
    value: &'a Expression<'a>,
    _: OptSite<'_>,
) -> Option<()> {
    if let Expression::ObjectExpression(obj) = value.without_parentheses() {
        let has_delta_ops = obj.properties.iter().any(|prop| match prop {
            ObjectPropertyKind::ObjectProperty(p) => {
                Lowerer::object_property_key_name(&p.key).as_deref() == Some("operations")
            }
            _ => false,
        });
        if has_delta_ops {
            return this.refuse_command_value(
                value,
                "`optimisticState` cannot carry a `StateDelta` (`{ operations: [...] }`); call the `useEntity` setter (`updateEntity(..., { rollbackId })`) before `serverAction` or `dispatchAction` instead.".to_string(),
            );
        }
    }
    match this.try_to_proto_cel(value) {
        Ok(cel) => sap.set_optimistic_state(cel),
        Err(LowerError::Unsupported { what, .. }) => {
            return this.refuse_command_value(
                value,
                format!("The optimistic state contains {what}, which the clients cannot evaluate, so this handler runs as a script instead of as a native command."),
            )
        }
        Err(LowerError::Budget) => return None,
    }
    Some(())
}

/// `onSuccess`/`onError`: a nested handler, lowered through the typed
/// pipeline. A hook that lowers to no commands used to be dropped from an
/// otherwise emitted action.
fn server_action_hook<'a>(
    this: &mut Lowerer<'a>,
    sap: &mut ServerActionParams,
    value: &'a Expression<'a>,
    site: OptSite<'_>,
) -> Option<()> {
    let is_error = site.key != "onSuccess";
    let prev_event = this.walk.handler_event.take();
    if is_error {
        this.walk.handler_event = Lowerer::callback_first_param_name(value)
            .map(|err| vec![(err, crate::expr::lower::ERROR_ROOT.to_string())]);
    }
    let cmds = this.jsx_expr_to_typed_commands(value);
    this.walk.handler_event = prev_event;
    if cmds.is_empty() && !handler_is_empty(value)
        || super::snapshot::commands_mention(&cmds, crate::expr::lower::ERROR_ROOT)
    {
        return this.refuse_command_value(
            value,
            format!(
                "The `{}` handler could not be lowered to native commands in full, so this handler runs as a script instead of as a native command.",
                site.key
            ),
        );
    }
    if is_error && super::snapshot::commands_mention(&cmds, crate::expr::lower::ACTION_ERROR_KEY) {
        let current = sap.error_state_key().to_str().unwrap_or_default().to_owned();
        if current.is_empty() {
            sap.set_error_state_key(crate::expr::lower::ACTION_ERROR_KEY);
        } else if current != crate::expr::lower::ACTION_ERROR_KEY {
            return this.refuse_command_value(
                value,
                "The `onError` handler reads `err.message`, which requires `errorStateKey` to remain unset.".to_string(),
            );
        }
    }
    let mut hooks = if site.key == "onSuccess" { sap.on_success_mut() } else { sap.on_error_mut() };
    for c in cmds {
        hooks.push(c);
    }
    Some(())
}

/// `onSuccess`/`onError` on an `AuthParams` command (`auth.signIn`,
/// `auth.signOut`, `auth.switchAccount`, `auth.refresh`).
fn auth_hook<'a>(
    this: &mut Lowerer<'a>,
    ap: &mut AuthParams,
    value: &'a Expression<'a>,
    site: OptSite<'_>,
) -> Option<()> {
    let is_error = site.key != "onSuccess";
    let prev_event = this.walk.handler_event.take();
    if is_error {
        let params = match value.get_inner_expression() {
            Expression::ArrowFunctionExpression(arrow) => Some(arrow.params.as_ref()),
            Expression::FunctionExpression(func) => Some(func.params.as_ref()),
            _ => None,
        };
        this.walk.handler_event = params.map(|p| {
            crate::expr::lower::handler_event_params(p, crate::expr::lower::AUTH_ERROR_ROOT)
        });
    }
    let cmds = this.jsx_expr_to_typed_commands(value);
    this.walk.handler_event = prev_event;
    if cmds.is_empty() && !handler_is_empty(value)
        || super::snapshot::commands_mention(&cmds, crate::expr::lower::AUTH_ERROR_ROOT)
    {
        return this.refuse_command_value(
            value,
            format!(
                "The `{}` handler could not be lowered to native commands in full, so this handler runs as a script instead of as a native command.",
                site.key
            ),
        );
    }
    let mut hooks = if site.key == "onSuccess" { ap.on_success_mut() } else { ap.on_error_mut() };
    for c in cmds {
        hooks.push(c);
    }
    Some(())
}

/// `onSuccess`/`onError` on a `NotificationsParams` command
/// (`notifications.requestPermission`, `notifications.register`, `notifications.unregister`).
fn notifications_hook<'a>(
    this: &mut Lowerer<'a>,
    np: &mut NotificationsParams,
    value: &'a Expression<'a>,
    site: OptSite<'_>,
) -> Option<()> {
    let is_error = site.key != "onSuccess";
    let prev_event = this.walk.handler_event.take();
    if is_error {
        let params = match value.get_inner_expression() {
            Expression::ArrowFunctionExpression(arrow) => Some(arrow.params.as_ref()),
            Expression::FunctionExpression(func) => Some(func.params.as_ref()),
            _ => None,
        };
        this.walk.handler_event = params.map(|p| {
            crate::expr::lower::handler_event_params(p, crate::expr::lower::AUTH_ERROR_ROOT)
        });
    }
    let cmds = this.jsx_expr_to_typed_commands(value);
    this.walk.handler_event = prev_event;
    if cmds.is_empty() && !handler_is_empty(value)
        || super::snapshot::commands_mention(&cmds, crate::expr::lower::AUTH_ERROR_ROOT)
    {
        return this.refuse_command_value(
            value,
            format!(
                "The `{}` handler could not be lowered to native commands in full, so this handler runs as a script instead of as a native command.",
                site.key
            ),
        );
    }
    let mut hooks = if site.key == "onSuccess" { np.on_success_mut() } else { np.on_error_mut() };
    for c in cmds {
        hooks.push(c);
    }
    Some(())
}
