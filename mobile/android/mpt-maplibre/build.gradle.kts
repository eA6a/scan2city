// MapLibre Native layer for MPT3D tilesets (Android library module).
// The Rust core (libmpt.so) is built by `npm run mobile:android` before every build.
plugins {
    id("com.android.library")
    id("org.jetbrains.kotlin.android")
}

// Pinned: src/main/cpp/mln/*.hpp mirror this version's CustomLayerHost ABI and its Vulkan
// parameters. Diff them against the MapLibre tag on every upgrade.
val maplibreVersion = "13.8.0"

android {
    namespace = "mpt.maplibre"
    compileSdk = 35
    ndkVersion = "28.2.13676358"

    defaultConfig {
        minSdk = 30 // AImageDecoder (texture decode) needs API 30
        ndk { abiFilters += listOf("arm64-v8a", "x86_64") }
        consumerProguardFiles("consumer-rules.pro")
    }

    externalNativeBuild {
        cmake { path = file("src/main/cpp/CMakeLists.txt") }
    }

    // Two builds of the layer, one per MapLibre renderer: the default android-sdk artifact draws
    // with Vulkan (13.4.0+), android-sdk-opengl with OpenGL ES 3. The app picks the flavor that
    // matches the MapLibre artifact it uses (missingDimensionStrategy("renderer", "vulkan")).
    flavorDimensions += "renderer"
    productFlavors {
        create("vulkan") {
            dimension = "renderer"
            isDefault = true
            externalNativeBuild { cmake { arguments += "-DMPT_BACKEND=VULKAN" } }
        }
        create("opengl") {
            dimension = "renderer"
            externalNativeBuild { cmake { arguments += "-DMPT_BACKEND=GL" } }
        }
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }
    kotlinOptions { jvmTarget = "17" }
}

dependencies {
    "vulkanApi"("org.maplibre.gl:android-sdk:$maplibreVersion")
    "openglApi"("org.maplibre.gl:android-sdk-opengl:$maplibreVersion")
}

val buildRustCore by tasks.registering(Exec::class) {
    description = "Cross-compile the shared Rust core (mpt-ffi) with cargo-ndk"
    workingDir = rootProject.file("../..") // repository root (package.json)
    commandLine(if (System.getProperty("os.name").startsWith("Windows")) listOf("cmd", "/c", "npm", "run", "mobile:android") else listOf("npm", "run", "mobile:android"))
}
tasks.named("preBuild") { dependsOn(buildRustCore) }
