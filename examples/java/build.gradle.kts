plugins { application }

dependencies { implementation(rootProject) }

java {
    toolchain { languageVersion = JavaLanguageVersion.of(17) }
}

application { mainClass = "Example" }

tasks.named<JavaExec>("run") {
    workingDir = rootDir.resolve("../..")
    standardInput = System.`in`
}
