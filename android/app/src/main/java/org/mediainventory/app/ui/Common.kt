package org.mediainventory.app.ui

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.foundation.selection.toggleable
import androidx.compose.material3.Checkbox
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.RadioButton
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.error
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import org.mediainventory.app.data.FieldSchema

@Composable
fun Heading(text: String, modifier: Modifier = Modifier, large: Boolean = false) {
    Text(
        text,
        style = if (large) MaterialTheme.typography.headlineMedium else MaterialTheme.typography.titleLarge,
        modifier = modifier.semantics { heading() }.padding(vertical = 8.dp),
    )
}

/** A message TalkBack reads out as soon as it appears or changes. */
@Composable
fun Status(text: String?, isError: Boolean = false) {
    if (text.isNullOrBlank()) return
    Text(
        text,
        color = if (isError) MaterialTheme.colorScheme.error else MaterialTheme.colorScheme.onSurface,
        style = MaterialTheme.typography.bodyLarge,
        modifier = Modifier
            .fillMaxWidth()
            .padding(vertical = 8.dp)
            .semantics { liveRegion = if (isError) LiveRegionMode.Assertive else LiveRegionMode.Polite },
    )
}

/** One schema field as the right control, with its hint and error. */
@Composable
fun SchemaField(field: FieldSchema, value: String, error: String?, onChange: (String) -> Unit) {
    val label = if (field.required) "${field.label} (required)" else field.label
    when {
        field.kind.type == "flag" -> {
            val checked = value == "true"
            Row(
                verticalAlignment = Alignment.CenterVertically,
                modifier = Modifier
                    .fillMaxWidth()
                    .toggleable(value = checked, role = Role.Checkbox) { onChange(if (it) "true" else "") }
                    .padding(vertical = 4.dp),
            ) {
                Checkbox(checked = checked, onCheckedChange = null)
                Text(label, modifier = Modifier.padding(start = 12.dp))
            }
        }
        field.kind.options.isNotEmpty() -> {
            Column(Modifier.fillMaxWidth().padding(vertical = 8.dp)) {
                Text(label, style = MaterialTheme.typography.titleMedium, modifier = Modifier.semantics { heading() })
                field.hint?.let { Text(it, style = MaterialTheme.typography.bodyMedium) }
                error?.let { ErrorText(it) }
                Column(Modifier.selectableGroup()) {
                    val options = if (field.required) field.kind.options else listOf(org.mediainventory.app.data.Option("", "Not specified")) + field.kind.options
                    options.forEach { option ->
                        Row(
                            verticalAlignment = Alignment.CenterVertically,
                            modifier = Modifier
                                .fillMaxWidth()
                                .selectable(selected = value == option.value, role = Role.RadioButton) { onChange(option.value) }
                                .padding(vertical = 4.dp),
                        ) {
                            RadioButton(selected = value == option.value, onClick = null)
                            Text(option.label, modifier = Modifier.padding(start = 12.dp))
                        }
                    }
                }
            }
        }
        else -> OutlinedTextField(
            value = value,
            onValueChange = onChange,
            label = { Text(label) },
            supportingText = (error ?: field.hint ?: listHint(field))?.let { { Text(it) } },
            isError = error != null,
            singleLine = field.kind.type != "long_text",
            minLines = if (field.kind.type == "long_text") 3 else 1,
            modifier = Modifier
                .fillMaxWidth()
                .padding(vertical = 4.dp)
                .semantics { if (error != null) error(error) },
        )
    }
}

private fun listHint(field: FieldSchema) = if (field.kind.type == "list") "Separate several with commas." else null

@Composable
fun ErrorText(text: String) {
    Text(text, color = MaterialTheme.colorScheme.error, style = MaterialTheme.typography.bodyMedium)
}

val Gap = Arrangement.spacedBy(8.dp)
