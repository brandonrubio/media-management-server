package org.mediainventory.app.ui

import androidx.activity.compose.BackHandler
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import org.mediainventory.app.data.ApiClient
import org.mediainventory.app.data.CategorySchema
import org.mediainventory.app.data.Credentials

/** Where the user is. Kept simple instead of a navigation library. */
sealed interface Screen {
    data object Browse : Screen
    data class Work(val id: Long) : Screen
    data class NewWork(val category: String) : Screen
    data class NewCopy(val workId: Long) : Screen
}

@Composable
fun MediaApp(credentials: Credentials) {
    var client by remember {
        mutableStateOf(credentials.load()?.let { ApiClient(it.server, it.token) })
    }
    var schemas by remember { mutableStateOf<List<CategorySchema>>(emptyList()) }
    val current = client
    if (current == null) {
        ConnectScreen { server, token, loaded, categories ->
            credentials.save(server, token)
            schemas = categories
            client = loaded
        }
        return
    }
    var stack by rememberSaveable(saver = ScreenStackSaver) { mutableStateOf(listOf<Screen>(Screen.Browse)) }
    fun push(screen: Screen) { stack = stack + screen }
    fun pop() { stack = stack.dropLast(1) }
    fun replaceTop(screen: Screen) { stack = stack.dropLast(1) + screen }
    BackHandler(enabled = stack.size > 1) { pop() }

    when (val screen = stack.last()) {
        Screen.Browse -> BrowseScreen(
            client = current,
            schemas = schemas,
            onSchemas = { schemas = it },
            onOpen = { push(Screen.Work(it)) },
            onAdd = { push(Screen.NewWork(it)) },
            onDisconnect = {
                credentials.clear()
                client = null
            },
        )
        is Screen.Work -> WorkScreen(
            client = current,
            id = screen.id,
            schemas = schemas,
            onBack = ::pop,
            onAddCopy = { push(Screen.NewCopy(screen.id)) },
            onDeleted = ::pop,
        )
        is Screen.NewWork -> FormScreen(
            client = current,
            schema = schemas.firstOrNull { it.key == screen.category },
            workId = null,
            onBack = ::pop,
            onSaved = { id -> replaceTop(Screen.Work(id)) },
        )
        is Screen.NewCopy -> FormScreen(
            client = current,
            schema = null,
            workId = screen.workId,
            schemas = schemas,
            onBack = ::pop,
            onSaved = { pop() },
        )
    }
}

/** Saves the back stack across rotation and process death. */
val ScreenStackSaver = androidx.compose.runtime.saveable.Saver<androidx.compose.runtime.MutableState<List<Screen>>, List<String>>(
    save = { state ->
        state.value.map {
            when (it) {
                Screen.Browse -> "browse"
                is Screen.Work -> "work:${it.id}"
                is Screen.NewWork -> "new:${it.category}"
                is Screen.NewCopy -> "copy:${it.workId}"
            }
        }
    },
    restore = { saved ->
        mutableStateOf(
            saved.mapNotNull {
                val (kind, arg) = (it.split(":", limit = 2) + "").let { p -> p[0] to p[1] }
                when (kind) {
                    "browse" -> Screen.Browse
                    "work" -> arg.toLongOrNull()?.let(Screen::Work)
                    "new" -> Screen.NewWork(arg)
                    "copy" -> arg.toLongOrNull()?.let(Screen::NewCopy)
                    else -> null
                }
            }.ifEmpty { listOf(Screen.Browse) },
        )
    },
)
