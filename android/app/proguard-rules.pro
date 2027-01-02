# The core's Kotlin calls its library through JNA, which finds both by their names.
-keep class com.sun.jna.** { *; }
-keepclassmembers class * extends com.sun.jna.** { public *; }
-keep class dev.hoomate.core.** { *; }
-dontwarn java.awt.**
