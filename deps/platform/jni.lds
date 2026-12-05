VERS_1.0 {
  # Export JNI symbols and ANativeActivity_onCreate.
  global:
    Java_*;
    JNI_OnLoad;
    JNI_OnUnload;
    ANativeActivity_onCreate;

  # Hide everything else.
  local:
    *;
};
