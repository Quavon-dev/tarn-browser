import com.android.build.api.variant.ResValue
import org.jetbrains.kotlin.gradle.dsl.JvmTarget

plugins {
    id("com.android.application") version "8.13.2"
    id("org.jetbrains.kotlin.android") version "2.3.21"
    id("org.jetbrains.kotlin.plugin.compose") version "2.3.21"
    id("org.cyclonedx.bom") version "3.5.1" apply false
}

android {
    namespace = "dev.tarn.android"
    compileSdk = 36

    defaultConfig {
        applicationId = "de.quavon.tarn"
        minSdk = 28
        targetSdk = 36
        versionCode = 12
        versionName = "0.3.0"
        testInstrumentationRunner = "dev.tarn.android.cards.Runner"
        ndk {
            abiFilters += "arm64-v8a"
        }
    }

    buildTypes {
        debug {
            applicationIdSuffix = ".debug"
        }
        release {
            isMinifyEnabled = true
            proguardFiles(getDefaultProguardFile("proguard-android-optimize.txt"), "rules.pro")
        }
    }

    androidComponents.onVariants { it.resValues.put(it.makeResValueKey("string", "application_id"), ResValue(it.applicationId.get())) }

    buildFeatures {
        buildConfig = true
        compose = true
        resValues = true
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }

    sourceSets["androidTest"].assets.srcDirs("../../../crates/mobile-core/tests/state")
    sourceSets["main"].jniLibs.srcDirs("../build/tarn/jni")
    sourceSets["main"].assets.srcDirs("../../../crates/ui/icons", "../../../crates/ui/brands")
}

kotlin {
    compilerOptions.jvmTarget = JvmTarget.JVM_17
}

dependencies {
    implementation(platform("androidx.compose:compose-bom:2026.06.01"))
    implementation("androidx.activity:activity-compose:1.12.4")
    implementation("androidx.compose.foundation:foundation")
    implementation("androidx.compose.ui:ui")
    implementation("androidx.swiperefreshlayout:swiperefreshlayout:1.1.0")
    implementation("androidx.webkit:webkit:1.18.0")
    testImplementation("junit:junit:4.13.2")
    androidTestImplementation("junit:junit:4.13.2")
}

// The release workflow writes the SBOM with -Psbom after the APK is uploaded, so the plugin never runs in its build.
if (providers.gradleProperty("sbom").isPresent) {
    apply(plugin = "org.cyclonedx.bom")
    tasks.named("cyclonedxDirectBom") { setProperty("includeConfigs", listOf("releaseRuntimeClasspath")) }
}
