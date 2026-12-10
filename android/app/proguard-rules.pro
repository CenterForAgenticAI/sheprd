-keep class org.sheprd.fleetlog.FleetLogNative { *; }
-keepclassmembers class * implements kotlinx.serialization.KSerializer { *; }
-dontwarn org.bouncycastle.**

# Google Play's review library names this compile-time annotation without shipping it.
-dontwarn com.google.android.gms.common.annotation.NoNullnessRewrite
