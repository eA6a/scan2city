# JNI: native code calls MptLayer.requestTile(int, String) and binds the native* methods by name
-keep class mpt.maplibre.MptLayer {
    native <methods>;
    private void requestTile(int, java.lang.String);
}
