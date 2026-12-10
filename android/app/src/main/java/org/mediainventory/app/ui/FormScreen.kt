package org.mediainventory.app.ui

import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Button
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TopAppBar
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.launch
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import org.mediainventory.app.data.ApiClient
import org.mediainventory.app.data.ApiException
import org.mediainventory.app.data.CategorySchema
import org.mediainventory.app.data.FieldError
import org.mediainventory.app.data.FieldSchema
import org.mediainventory.app.data.appliesList

/** Turns typed values into the JSON the API expects; blanks are left out. */
fun fieldsToJson(fields: List<FieldSchema>, values: Map<String, String>): JsonObject {
    val out = LinkedHashMap<String, JsonElement>()
    for (field in fields) {
        val raw = values[field.key].orEmpty().trim()
        if (raw.isEmpty()) continue
        out[field.key] = when (field.kind.type) {
            "flag" -> JsonPrimitive(raw == "true")
            "list" -> JsonArray(raw.split(',').map { it.trim() }.filter { it.isNotEmpty() }.map(::JsonPrimitive))
            "number", "year" -> raw.toLongOrNull()?.let(::JsonPrimitive) ?: JsonPrimitive(raw)
            else -> JsonPrimitive(raw)
        }
    }
    return JsonObject(out)
}

/**
 * Whether a field is worth asking for now: format-specific fields follow the
 * chosen format, and dependent fields follow their tick box or choice.
 */
fun isFieldVisible(field: FieldSchema, all: List<FieldSchema>, values: Map<String, String>): Boolean {
    if (field.depends_on != null) {
        val other = values[field.depends_on]
        val shown = field.depends_values?.contains(other) ?: (other == "true")
        if (!shown) return false
    }
    val applies = field.appliesList()
    if (applies == listOf("always")) return true
    val format = values["format"].orEmpty()
    if (format.isEmpty()) return false
    val digital = all.firstOrNull { it.key == "format" }?.kind?.options?.firstOrNull { it.value == format }?.digital ?: false
    return when (applies) {
        listOf("physical") -> !digital
        listOf("storefront") -> digital || format == "code_in_box"
        else -> format in applies
    }
}

/** Maps API field names to form keys: "title" → "work.title", "copies[0].format" → "copy.format". */
fun formErrorKey(error: FieldError, addingCopy: Boolean): String = when {
    error.field.startsWith("copies[0].") -> "copy." + error.field.removePrefix("copies[0].")
    addingCopy -> "copy." + error.field
    else -> "work." + error.field
}

/**
 * Add a title (its fields and a first copy), or add a copy to [workId].
 * The fields come from the server's schema, so new fields need no app update.
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun FormScreen(
    client: ApiClient,
    schema: CategorySchema?,
    workId: Long?,
    onBack: () -> Unit,
    onSaved: (Long) -> Unit,
    schemas: List<CategorySchema> = emptyList(),
) {
    var category by remember { mutableStateOf(schema) }
    var workTitle by remember { mutableStateOf("") }
    val values = remember { mutableStateMapOf<String, String>() }
    var errors by remember { mutableStateOf<Map<String, String>>(emptyMap()) }
    var status by remember { mutableStateOf<String?>(null) }
    var busy by remember { mutableStateOf(false) }
    val scope = rememberCoroutineScope()
    val addingCopy = workId != null

    LaunchedEffect(workId) {
        if (workId != null) {
            runCatching { client.work(workId) }.onSuccess { w ->
                workTitle = w.title
                category = schemas.firstOrNull { it.key == w.category } ?: client.categories().items.first { it.key == w.category }
            }.onFailure { status = "Could not load: ${it.message}" }
        }
    }

    val heading = when {
        addingCopy -> "Add a copy of “$workTitle”"
        else -> "Add a ${category?.label?.lowercase() ?: "title"}"
    }
    Scaffold(
        topBar = {
            TopAppBar(title = { Text(heading) }, navigationIcon = { TextButton(onClick = onBack) { Text("Cancel") } })
        },
    ) { padding ->
        Column(
            Modifier
                .fillMaxSize()
                .padding(padding)
                .imePadding()
                .verticalScroll(rememberScrollState())
                .padding(16.dp),
        ) {
            val c = category
            if (c == null) {
                Status(status ?: "Loading…", isError = status != null)
                return@Column
            }
            Heading(heading, large = true)
            if (errors.isNotEmpty()) {
                Status("There ${if (errors.size == 1) "is 1 problem" else "are ${errors.size} problems"}: " + errors.values.joinToString(" "), isError = true)
            }
            if (!addingCopy) {
                val workValues = values.filterKeys { it.startsWith("work.") }.mapKeys { it.key.removePrefix("work.") }
                c.work_fields.filter { isFieldVisible(it, c.work_fields, workValues) }.forEach { field ->
                    SchemaField(field, values["work.${field.key}"].orEmpty(), errors["work.${field.key}"]) {
                        values["work.${field.key}"] = it
                    }
                }
                Heading("Your copy")
            }
            val copyValues = values.filterKeys { it.startsWith("copy.") }.mapKeys { it.key.removePrefix("copy.") }
            c.copy_fields.filter { isFieldVisible(it, c.copy_fields, copyValues) }.forEach { field ->
                SchemaField(field, values["copy.${field.key}"].orEmpty(), errors["copy.${field.key}"]) {
                    values["copy.${field.key}"] = it
                }
            }
            Button(
                enabled = !busy,
                onClick = {
                    busy = true
                    errors = emptyMap()
                    status = "Saving…"
                    val work = values.filterKeys { it.startsWith("work.") }.mapKeys { it.key.removePrefix("work.") }
                    val copy = fieldsToJson(c.copy_fields, values.filterKeys { it.startsWith("copy.") }.mapKeys { it.key.removePrefix("copy.") })
                    scope.launch {
                        try {
                            if (workId != null) {
                                client.addCopy(workId, copy)
                                onSaved(workId)
                            } else {
                                val body = fieldsToJson(c.work_fields, work).toMutableMap()
                                body["category"] = JsonPrimitive(c.key)
                                if (copy.isNotEmpty()) body["copies"] = JsonArray(listOf(copy))
                                onSaved(client.createWork(JsonObject(body)).id)
                            }
                        } catch (e: ApiException) {
                            errors = e.fieldErrors.associate { formErrorKey(it, addingCopy) to it.message }
                            status = if (errors.isEmpty()) e.message else null
                        } catch (e: Exception) {
                            status = "Could not save: ${e.message}"
                        }
                        busy = false
                    }
                },
                modifier = Modifier.fillMaxWidth().padding(vertical = 16.dp),
            ) { Text(if (addingCopy) "Add copy" else "Add title") }
            Status(status, isError = status?.startsWith("Could not") == true)
        }
    }
}
