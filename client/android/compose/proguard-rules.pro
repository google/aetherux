# ProGuard and R8 shrinking rules for AetherUX Android SDK
#
# Everything here exists because the native library resolves it *by name* at
# runtime -- through RegisterNatives, FindClass, or GetMethodID -- so R8 cannot
# see the reference and will happily rename or remove it. The symptom is a
# release-only UnsatisfiedLinkError or NoSuchMethodError; debug builds, which
# are not minified, hide all of it.

# Every native method registered in JNI_OnLoad via RegisterNatives must be kept
# unconditionally (not -keepclasseswithmembernames / allowshrinking). Otherwise
# R8 removes any native method not directly invoked by the host app, causing
# JNI_OnLoad to fail with NoSuchMethodError -> JNI_ERR -> UnsatisfiedLinkError.
-keep,includedescriptorclasses class com.google.aetherux.render.JniSafe {
    native <methods>;
}
-keep,includedescriptorclasses class com.google.aetherux.render.StateStore {
    native <methods>;
    public static com.google.aetherux.render.AetherLocaleFormatter obtainDefaultLocaleFormatter();
}
-keep,includedescriptorclasses class com.google.aetherux.render.AotEngine {
    native <methods>;
}
-keep,includedescriptorclasses class com.google.aetherux.render.Router {
    native <methods>;
}
-keep,includedescriptorclasses class com.google.aetherux.render.AetherHostState {
    native <methods>;
}
-keep,includedescriptorclasses class com.google.aetherux.render.LayoutCache {
    native <methods>;
}
-keep,includedescriptorclasses class com.google.aetherux.render.DirectJniBridge {
    native <methods>;
}
# The generated node accessor bridge, split over UpbNodeBridge0, UpbNodeBridge1, ...
-keep,includedescriptorclasses class com.google.aetherux.render.UpbNodeBridge* {
    native <methods>;
}
-keep,includedescriptorclasses class com.google.aetherux.render.UpbTreeBridge {
    native <methods>;
}
-keep,includedescriptorclasses class com.google.aetherux.render.FlatSceneBridge {
    native <methods>;
}
-keep,includedescriptorclasses class com.google.aetherux.render.ScriptModules {
    native <methods>;
}
-keepclasseswithmembers,includedescriptorclasses class com.google.aetherux.render.** {
    native <methods>;
}

# Locale formatter resolved via GetMethodID on the instance returned by
# StateStore.obtainDefaultLocaleFormatter() or passed to setLocaleFormatter().
-keep class com.google.aetherux.render.AetherLocaleFormatter {
    public java.lang.String currentLocale();
    public java.lang.String formatNumberJni(...);
    public java.lang.String formatDateTimeJni(...);
    public java.lang.String formatRelativeTimeJni(...);
    public java.lang.String formatListJni(...);
}

# Callback interfaces whose methods are resolved with GetMethodID by name and
# signature. The previous rule here named
# `com.google.aetherux.render.AetherStateStore$StateChangeListener`, which is not a
# class that exists -- so the listener interface was never actually kept.
#
# Note the bridge resolves these with GetObjectClass(listener) followed by
# GetMethodID, i.e. against the *runtime* class of whatever was passed in, not
# against the interface. These rules are still the right ones because R8 keeps
# overrides of a kept virtual method, so keeping the interface method transitively
# keeps every implementation -- including the anonymous objects and lambdas
# Kotlin generates at the call sites. That is the part worth re-checking if a
# future R8 changes its override semantics, because the failure mode is a
# release-only NoSuchMethodError at listener registration.
-keep interface com.google.aetherux.render.StateStore$StateChangeListener { *; }
-keep interface com.google.aetherux.render.AetherHostState$LayoutChangeListener { *; }
-keep interface com.google.aetherux.render.DirectLayoutChangeListener { *; }

# The storage provider passed into LayoutCache.initialize: native caches a
# jmethodID for each of these four by name and signature, so neither the class
# nor the four methods may be renamed. Resolved via GetObjectClass as above, so
# a subclass that overrides any of the four is covered by the same override rule.
-keep class com.google.aetherux.render.StorageProvider {
    public byte[] getItem(java.lang.String, java.lang.String);
    public void setItem(java.lang.String, java.lang.String, byte[], int);
    public void removeItem(java.lang.String, java.lang.String);
    public void clearNamespace(java.lang.String);
}

# The system camera and viewfinder modules, which DeviceHardware loads with Class.forName
# when their underlying Google Code Scanner or CameraX runtime is on the classpath.
-if class com.google.mlkit.vision.codescanner.GmsBarcodeScanning
-keep class com.google.aetherux.scanner.AetherScannerModule {
    public <init>();
}
-dontwarn com.google.mlkit.vision.codescanner.**
-dontwarn com.google.mlkit.vision.barcode.**
-dontwarn com.google.mlkit.common.**
-dontwarn com.google.android.gms.tasks.**

-if class androidx.camera.lifecycle.ProcessCameraProvider
-keep class com.google.aetherux.viewfinder.AetherViewfinderModule {
    public <init>();
}
-dontwarn androidx.camera.**

# Preserve optional reflection-resolved members on ThreeLiveFilamentRenderer when
# `@aether/three-live` is linked (`ThreeLiveView.kt` reads `orbit` and probes `setShadow`,
# and `ThreeLiveAnimationBridge.kt` probes the v2.4+ deterministic animation transport API).
-if class com.google.threelive.filament.ThreeLiveFilamentRenderer
-keepclassmembers class com.google.threelive.filament.ThreeLiveFilamentRenderer {
    public *** getOrbit();
    public void setShadow(float, float);
    public *** getAnimationPlaybackState();
    public boolean selectAnimation(int, java.lang.Boolean);
    public boolean selectAnimation(java.lang.String, java.lang.Boolean);
    public boolean selectAnimation(int, boolean);
    public boolean selectAnimation(java.lang.String, boolean);
    public void setAnimationPlaying(boolean);
    public void setAnimationSpeed(double);
    public void setAnimationLoop(boolean);
    public void seekAnimation(double);
}
-if class com.google.threelive.ThreeLiveAnimationSnapshot
-keep class com.google.threelive.ThreeLiveAnimationSnapshot { *; }
-dontwarn com.google.threelive.ThreeLiveAnimationSnapshot

# Preserve optional reflection-resolved `:robotics:android` controller/replay classes
# loaded by `ThreeLiveRoboticsBridge.kt` when a host app links `com.google.threelive:robotics`.
-if class com.google.threelive.robotics.ThreeLiveRoboticsController
-keep class com.google.threelive.robotics.** { *; }
-dontwarn com.google.threelive.robotics.**

# Preserve optional reflection-resolved `@aether/spatial-panel` host registry
# symbols loaded by `ThreeLiveSpatialHostBridge.kt` when both packages are linked.
-if class com.google.aetherux.views.spatialpanel.SpatialPanelHostRegistry
-keep class com.google.aetherux.views.spatialpanel.SpatialPanelHostRegistry {
    public static ** INSTANCE;
    public boolean registerIfAbsent(com.google.aetherux.render.StateStore, java.lang.String, com.google.aetherux.views.spatialpanel.SpatialPanelHost);
    public void unregister(com.google.aetherux.render.StateStore, java.lang.String, com.google.aetherux.views.spatialpanel.SpatialPanelHost);
}
-if class com.google.aetherux.views.spatialpanel.SpatialPanelHostRegistry
-keep interface com.google.aetherux.views.spatialpanel.SpatialPanelHost { *; }
-if class com.google.aetherux.views.spatialpanel.SpatialPanelHostRegistry
-keep class com.google.aetherux.views.spatialpanel.SpatialProjectedPoint {
    public <init>(float, float, float, boolean);
}

