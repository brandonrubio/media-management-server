package org.mediainventory.app.ui

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.ListItem
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.PrimaryScrollableTabRow
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Tab
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TopAppBar
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.launch
import org.mediainventory.app.data.ApiClient
import org.mediainventory.app.data.CategorySchema
import org.mediainventory.app.data.Labels
import org.mediainventory.app.data.Work

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun BrowseScreen(
    client: ApiClient,
    schemas: List<CategorySchema>,
    onSchemas: (List<CategorySchema>) -> Unit,
    onOpen: (Long) -> Unit,
    onAdd: (String) -> Unit,
    onDisconnect: () -> Unit,
) {
    var tab by rememberSaveable { mutableIntStateOf(0) }
    var query by rememberSaveable { mutableStateOf("") }
    var works by remember { mutableStateOf<List<Work>>(emptyList()) }
    var total by remember { mutableIntStateOf(0) }
    var status by remember { mutableStateOf<String?>(null) }
    var isError by remember { mutableStateOf(false) }
    var reload by remember { mutableIntStateOf(0) }
    val scope = rememberCoroutineScope()
    val context = LocalContext.current
    val category = schemas.getOrNull(tab - 1)

    LaunchedEffect(Unit) {
        if (schemas.isEmpty()) runCatching { onSchemas(client.categories().items) }
    }
    LaunchedEffect(tab, reload, schemas.size) {
        status = "Loading…"
        isError = false
        try {
            val page = client.works(query, category?.key)
            works = page.items
            total = page.total
            status = when {
                page.total == 0 && query.isNotBlank() -> "No titles match “$query”."
                page.total == 0 -> "No titles yet."
                page.total == 1 -> "1 title."
                else -> "${page.total} titles."
            }
        } catch (e: Exception) {
            status = "Could not load: ${e.message}"
            isError = true
        }
    }

    Scaffold(
        topBar = {
            TopAppBar(
                title = { Heading("Inventory") },
                actions = {
                    TextButton(onClick = {
                        scope.launch { status = exportAndShare(context, client) }
                    }) { Text("Export") }
                    TextButton(onClick = onDisconnect) { Text("Disconnect") }
                },
            )
        },
    ) { padding ->
        Column(Modifier.fillMaxSize().padding(padding)) {
            PrimaryScrollableTabRow(selectedTabIndex = tab, edgePadding = 8.dp) {
                Tab(selected = tab == 0, onClick = { tab = 0 }, text = { Text("Everything") })
                schemas.forEachIndexed { i, s ->
                    Tab(selected = tab == i + 1, onClick = { tab = i + 1 }, text = { Text(s.plural) })
                }
            }
            OutlinedTextField(
                value = query,
                onValueChange = { query = it },
                label = { Text("Search") },
                supportingText = { Text("Title, people, platform or ISBN. Typos are fine.") },
                singleLine = true,
                keyboardOptions = KeyboardOptions(imeAction = ImeAction.Search),
                keyboardActions = KeyboardActions(onSearch = { reload++ }),
                modifier = Modifier.fillMaxWidth().padding(horizontal = 16.dp),
            )
            val addTo = category ?: schemas.firstOrNull()
            if (addTo != null) {
                TextButton(onClick = { onAdd(addTo.key) }, modifier = Modifier.padding(horizontal = 8.dp)) {
                    Text("Add ${addTo.label.lowercase()}")
                }
            }
            Column(Modifier.padding(horizontal = 16.dp)) { Status(status, isError) }
            LazyColumn(Modifier.fillMaxSize()) {
                items(works, key = { it.id }) { work ->
                    val schema = schemas.firstOrNull { it.key == work.category }
                    val formats = work.copies.joinToString("; ") { Labels.copySummary(schema, it) }
                    ListItem(
                        headlineContent = { Text(work.title + (work.year?.let { " ($it)" } ?: "")) },
                        supportingContent = {
                            Text(listOfNotNull(schema?.label, formats.ifEmpty { null }).joinToString(": "))
                        },
                        // One focus stop per title; activating it opens the title.
                        modifier = Modifier
                            .clickable(onClickLabel = "Open") { onOpen(work.id) }
                            .semantics(mergeDescendants = true) {},
                    )
                    HorizontalDivider()
                }
            }
        }
    }
}
