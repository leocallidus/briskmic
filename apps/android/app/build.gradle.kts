plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.plugin.compose")
}
val projectRoot = rootDir.resolve("../..").canonicalFile
android {
    namespace = "app.briskmic.android"
    compileSdk = 37
    ndkVersion = "30.0.16248370"
    defaultConfig {
        applicationId = "app.briskmic.android"
        minSdk = 29
        targetSdk = 37
        versionCode = 8
        versionName = "0.1.0"
        ndk { abiFilters += "arm64-v8a" }
    }
    buildTypes {
        debug { applicationIdSuffix = ".debug" }
        release {
            isMinifyEnabled = true
            isShrinkResources = true
            proguardFiles(getDefaultProguardFile("proguard-android-optimize.txt"), "proguard-rules.pro")
        }
    }
    buildFeatures { compose = true }
    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }
    sourceSets.getByName("main").jniLibs.directories.add("build/native")
}
val nativeBuild = tasks.register<Exec>("nativeBuild") {
    workingDir = projectRoot
    val isWindows = System.getProperty("os.name").lowercase().contains("windows")
    // Native JNI consumes all shared Rust crates; any change to them must
    // invalidate this task (AT28 incremental-build requirement).
    inputs.files(fileTree(projectRoot.resolve("crates")) {
        include("**/*.rs", "**/Cargo.toml", "**/build.rs")
        exclude("**/.old-*/**", "**/.old/**", "**/.old-examples/**")
    })
    inputs.files(projectRoot.resolve("Cargo.lock"), projectRoot.resolve("Cargo.toml"))
    outputs.file(layout.buildDirectory.file("native/arm64-v8a/libbriskmic.so"))
    if (isWindows) {
        inputs.file(projectRoot.resolve("scripts/android-native.ps1"))
        commandLine("powershell", "-NoProfile", "-ExecutionPolicy", "Bypass", "-File", projectRoot.resolve("scripts/android-native.ps1").toString())
    } else {
        inputs.file(projectRoot.resolve("scripts/android-native.sh"))
        commandLine("bash", "scripts/android-native.sh")
    }
}
tasks.named("preBuild") { dependsOn(nativeBuild) }
dependencies {
    implementation(platform("androidx.compose:compose-bom:2026.09.00"))
    implementation("androidx.compose.material3:material3:1.5.0")
    implementation("androidx.compose.ui:ui")
    implementation("androidx.activity:activity-compose:1.13.0")
    implementation("androidx.core:core-ktx:1.18.0")
    testImplementation("junit:junit:4.13.2")
}
