plugins {
    application
    kotlin("jvm")
}

dependencies { implementation(rootProject) }

kotlin {
    jvmToolchain(17)
    compilerOptions { allWarningsAsErrors = true }
}

application { mainClass = "MainKt" }

tasks.named<JavaExec>("run") {
    workingDir = rootDir.resolve("../..")
    standardInput = System.`in`
}
