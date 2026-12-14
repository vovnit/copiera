// The Rust core packaged for Android: generated Kotlin bindings + native libraries.
// Both are produced from the Cargo workspace on every build (incrementally), so the Kotlin API
// can never drift from the Rust one. Needs `cargo`, `cargo-ndk` and the Android NDK.
import javax.inject.Inject

plugins {
    alias(libs.plugins.android.library)
}

val repoRoot: File = rootDir.resolve("../..").canonicalFile

abstract class RustTask : DefaultTask() {
    @get:Inject abstract val exec: ExecOperations
    @get:InputFiles @get:PathSensitive(PathSensitivity.RELATIVE) abstract val sources: ConfigurableFileCollection
    @get:Internal abstract val workDir: DirectoryProperty
    @get:Input abstract val command: ListProperty<String>
    @get:OutputDirectory abstract val outputDir: DirectoryProperty

    @TaskAction
    fun run() {
        val out = outputDir.get().asFile
        out.deleteRecursively()
        out.mkdirs()
        exec.exec {
            workingDir = this@RustTask.workDir.get().asFile
            commandLine(command.get() + out.absolutePath)
        }
    }
}

val rustSources = fileTree(repoRoot) {
    include("crates/**/*.rs", "crates/**/Cargo.toml", "crates/api/uniffi.toml", "Cargo.lock")
}

val generateBindings = tasks.register<RustTask>("generateBindings") {
    sources.from(rustSources)
    workDir.set(repoRoot)
    command.set(listOf("bash", "scripts/gen-bindings.sh", "kotlin"))
    outputDir.set(layout.buildDirectory.dir("generated/uniffi"))
}

val buildRustLibraries = tasks.register<RustTask>("buildRustLibraries") {
    sources.from(rustSources)
    workDir.set(repoRoot)
    val profile = if (gradle.startParameter.taskNames.any { it.contains("Release") }) "release" else "debug"
    command.set(listOf("bash", "scripts/build-android.sh", profile))
    outputDir.set(layout.buildDirectory.dir("generated/jniLibs"))
}

android {
    namespace = "io.github.vovnit.copiera.core"
    // Current Compose libraries require API 37 minor level 2 to compile against.
    compileSdk {
        version = release(37) { minorApiLevel = 2 }
    }
    ndkVersion = "30.0.16248370"
    defaultConfig {
        minSdk = 29
        consumerProguardFiles("consumer-rules.pro")
    }
}

androidComponents {
    onVariants { variant ->
        variant.sources.kotlin?.addGeneratedSourceDirectory(generateBindings, RustTask::outputDir)
        variant.sources.jniLibs?.addGeneratedSourceDirectory(buildRustLibraries, RustTask::outputDir)
    }
}

dependencies {
    // UniFFI's Kotlin bindings call the native library through JNA.
    api("${libs.jna.get()}@aar")
    implementation(libs.kotlinx.coroutines)
}
