plugins {
    `java-library`
    kotlin("jvm") version "2.5.0" apply false
}

group = "io.github.pasquelin"
version = "0.2.0"

java {
    toolchain { languageVersion = JavaLanguageVersion.of(17) }
}

dependencies {
    api("com.google.code.gson:gson:2.15.0")
}

tasks.withType<JavaCompile>().configureEach {
    options.encoding = "UTF-8"
    options.compilerArgs.addAll(listOf("-Xlint:all", "-Werror"))
}

// Plays the cases of sdk/conformity, without a test library.
val conformity = tasks.register<JavaExec>("conformity") {
    classpath = sourceSets.test.get().runtimeClasspath
    mainClass = "io.github.pasquelin.localassistant.Conformity"
    args(rootDir.resolve("../..").canonicalPath)
}

tasks.test { enabled = false }
tasks.check { dependsOn(conformity) }
