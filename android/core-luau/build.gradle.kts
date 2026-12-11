import java.util.Properties

plugins {
    alias(libs.plugins.android.library)
    alias(libs.plugins.kotlin.android)
    alias(libs.plugins.kotlin.serialization)
}

// Gradle downloads both where they are missing, once the SDK licenses are accepted.
val ndkRelease = libs.versions.ndk.get()
val cmakeRelease = libs.versions.cmake.get()

android {
    namespace = "org.sheprd.luau"
    compileSdk = 36
    ndkVersion = ndkRelease

    defaultConfig {
        minSdk = 29
        externalNativeBuild {
            cmake {
                targets("sheprd_luau")
                // Android 15 phones may use 16 KB pages; NDK 28 makes this the default.
                arguments("-DANDROID_SUPPORT_FLEXIBLE_PAGE_SIZES=ON")
            }
        }
    }

    externalNativeBuild {
        cmake {
            path = file("src/main/cpp/CMakeLists.txt")
            version = cmakeRelease
        }
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_21
        targetCompatibility = JavaVersion.VERSION_21
    }

    kotlinOptions {
        jvmTarget = "21"
    }
}

dependencies {
    api(libs.kotlinx.serialization.json)
    testImplementation(libs.junit)
}

// What both phones run components with, packaged from its one source rather
// than copied into this module.
val components = rootDir.resolve("../design/components")
val stageKit = tasks.register<Sync>("stageKit") {
    from(components.resolve("kit.luau"))
    into(layout.buildDirectory.dir("generated/kit/org/sheprd/luau"))
}
android.sourceSets["main"].resources.srcDir(layout.buildDirectory.dir("generated/kit"))
tasks.named("preBuild") { dependsOn(stageKit) }

// The same library for this computer, so unit tests run components in the
// real VM on the JVM. They find it through `sheprd.luau.library`.
val hostBuild = layout.buildDirectory.dir("host-luau")
val sdk = System.getenv("ANDROID_HOME")
    ?: rootDir.resolve("local.properties").takeIf { it.isFile }
        ?.let { file -> Properties().apply { file.inputStream().use(::load) }.getProperty("sdk.dir") }
val hostCmake = sdk?.let { File(it, "cmake/$cmakeRelease/bin/cmake") }?.takeIf { it.canExecute() }?.path ?: "cmake"
val configureHostLuau = tasks.register<Exec>("configureHostLuau") {
    val sources = file("src/main/cpp")
    inputs.file(sources.resolve("CMakeLists.txt"))
    outputs.file(hostBuild.map { it.file("CMakeCache.txt") })
    commandLine(
        hostCmake, "-S", sources.path, "-B", hostBuild.get().asFile.path,
        "-DCMAKE_BUILD_TYPE=Release", "-DJAVA_HOME=${System.getProperty("java.home")}",
    )
}
val buildHostLuau = tasks.register<Exec>("buildHostLuau") {
    dependsOn(configureHostLuau)
    inputs.dir("src/main/cpp")
    outputs.file(hostBuild.map { it.file(System.mapLibraryName("sheprd_luau")) })
    commandLine(hostCmake, "--build", hostBuild.get().asFile.path, "--parallel", "--target", "sheprd_luau")
}

tasks.withType<Test>().configureEach {
    dependsOn(buildHostLuau)
    inputs.dir(components)
    systemProperty("sheprd.luau.library", hostBuild.get().file(System.mapLibraryName("sheprd_luau")).asFile.path)
    systemProperty("sheprd.components", components.path)
}
