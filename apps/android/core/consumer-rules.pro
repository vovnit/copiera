# JNA and the generated UniFFI bindings are reached reflectively from native code.
-keep class com.sun.jna.** { *; }
-keep class * implements com.sun.jna.** { *; }
-keep class io.github.vovnit.copiera.core.** { *; }
-dontwarn java.awt.**
