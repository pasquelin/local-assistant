import com.google.gson.Gson
import com.google.gson.JsonArray
import com.google.gson.JsonElement
import com.google.gson.JsonObject
import com.google.gson.JsonParser
import io.github.pasquelin.localassistant.Approval
import io.github.pasquelin.localassistant.AssistantException
import io.github.pasquelin.localassistant.Event
import io.github.pasquelin.localassistant.Host
import io.github.pasquelin.localassistant.LocalAssistant
import io.github.pasquelin.localassistant.MissingModelsException
import io.github.pasquelin.localassistant.Options
import io.github.pasquelin.localassistant.Question
import io.github.pasquelin.localassistant.StopSignal
import java.io.File
import java.nio.file.Path

/** Two actions are enough to see Kotlin use the library. The Java example has more. */
private class Library {
    private class Loan(val id: String, val bookId: String, val memberId: String, var daysLeft: Int)
    private class Book(val id: String, val title: String)
    private class Data(val books: List<Book>, val loans: List<Loan>)

    private val data = Gson().fromJson(read("data.json"), Data::class.java)

    fun application(): JsonObject = read("application.json").apply {
        val kept = getAsJsonArray("actions").filter { it.asJsonObject["id"].asString in setOf("list_loans", "extend_loan") }
        add("actions", JsonArray().apply { kept.forEach(::add) })
        // Books are found by the list of loans here.
        remove("records")
    }

    fun run(action: String, values: JsonObject): JsonElement = when (action) {
        "list_loans" -> JsonArray().apply { data.loans.forEach { add(described(it)) } }
        "extend_loan" -> {
            val id = values["loanId"].asString
            val loan = data.loans.find { it.id == id } ?: error("$id does not exist")
            loan.daysLeft += values["days"].asInt
            described(loan)
        }
        else -> error("$action does not exist")
    }

    private fun described(loan: Loan) = Gson().toJsonTree(loan).asJsonObject.apply {
        addProperty("book", data.books.find { it.id == loan.bookId }?.title)
    }

    private fun read(file: String) =
        JsonParser.parseString(File("examples/library/$file").readText()).asJsonObject
}

private fun answer(question: String): String? {
    print("$question ")
    return readlnOrNull()
}

private fun agrees(question: String) = answer("$question (yes/no)") == "yes"

/** The SDK gives no interface: this example asks in the terminal, a window would show a card. */
private class Desk(private val library: Library) : Host {
    override fun run(action: String, values: JsonObject) = library.run(action, values)

    override fun approve(approval: Approval, stop: StopSignal): JsonObject? {
        println("\n${approval.action} ${approval.effect}")
        approval.lines.forEach { println("  ${it.label}: ${it.value}") }
        approval.fields.forEach { println("  ${it.label}: ${it.value}") }
        if (!agrees("Accept?")) return null
        return JsonObject().apply { approval.fields.forEach { add(it.name, it.value) } }
    }

    override fun ask(questions: List<Question>, stop: StopSignal): List<List<String>>? = questions.map { own ->
        println("\n${own.question}")
        own.choices.forEach { println("  - $it") }
        val given = answer(if (own.isMultiple) "Your answers, with a comma between them:" else "Your answer:") ?: return null
        if (own.isMultiple) given.split(",").map(String::trim) else listOf(given)
    }

    override fun onEvent(event: Event) = when (event) {
        is Event.Text -> print(event.text)
        is Event.NotKept -> println("(not kept: ${event.reason})")
        is Event.Person -> println("> ${event.text}")
        is Event.Started -> println("… ${event.title}")
        is Event.Ended -> if (event.isDone) Unit else println("  not done")
        is Event.Forgotten -> println("(${event.count} old messages are forgotten)")
        is Event.Online -> println("(online model: ${event.model}, ${event.address})")
    }

    override fun onError(error: Throwable) = println("\n$error")
}

fun main() {
    val library = Library()
    val program = Path.of(System.getenv("LOCAL_ASSISTANT") ?: "target/release/local-assistant").toAbsolutePath()
    val settings = JsonParser.parseString(System.getenv("SETTINGS") ?: "{}").asJsonObject
    LocalAssistant.start(Options(program, library.application(), settings, listOf()), Desk(library)).use { assistant ->
        println("The models open…")
        try {
            assistant.open()
        } catch (missing: MissingModelsException) {
            for (model in missing.models()) {
                if (!agrees("Download ${model.name} (${model.bytes / 1_000_000} MB, licence ${model.license})?")) return
                assistant.downloadModel(model.id)
            }
            assistant.open()
        }
        while (true) {
            val request = answer("\n>") ?: return
            try {
                if (request.isNotBlank()) assistant.ask(request)
            } catch (error: AssistantException) {
                print(error.message)
            }
            println()
        }
    }
}
