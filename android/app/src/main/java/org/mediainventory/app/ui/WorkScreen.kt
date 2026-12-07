package org.mediainventory.app.ui

import android.graphics.BitmapFactory
import android.net.Uri
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.Image
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Scaffold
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
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import androidx.core.content.FileProvider
import java.io.File
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonPrimitive
import org.mediainventory.app.data.ApiClient
import org.mediainventory.app.data.CategorySchema
import org.mediainventory.app.data.Copy
import org.mediainventory.app.data.Labels
import org.mediainventory.app.data.Work

fun workValue(work: Work, key: String): JsonElement? = when (key) {
    "title" -> JsonPrimitive(work.title)
    "year" -> work.year?.let(::JsonPrimitive)
    "creators" -> JsonArray(work.creators.map(::JsonPrimitive))
    "genres" -> JsonArray(work.genres.map(::JsonPrimitive))
    "notes" -> work.notes?.let(::JsonPrimitive)
    else -> work.details[key]
}

fun copyValue(copy: Copy, key: String): JsonElement? = when (key) {
    "format" -> JsonPrimitive(copy.format)
    "platform" -> copy.platform?.let(::JsonPrimitive)
    "storefront" -> copy.storefront?.let(::JsonPrimitive)
    "edition" -> copy.edition?.let(::JsonPrimitive)
    "identifier" -> copy.identifier?.let(::JsonPrimitive)
    "condition" -> copy.condition?.let(::JsonPrimitive)
    "location" -> copy.location?.let(::JsonPrimitive)
    "acquired_on" -> copy.acquired_on?.let(::JsonPrimitive)
    "notes" -> copy.notes?.let(::JsonPrimitive)
    else -> copy.details[key]
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun WorkScreen(
    client: ApiClient,
    id: Long,
    schemas: List<CategorySchema>,
    onBack: () -> Unit,
    onAddCopy: () -> Unit,
    onDeleted: () -> Unit,
) {
    var work by remember { mutableStateOf<Work?>(null) }
    var status by remember { mutableStateOf<String?>("Loading…") }
    var isError by remember { mutableStateOf(false) }
    var reload by remember { mutableIntStateOf(0) }
    var confirmDelete by remember { mutableStateOf(false) }
    var photoCopy by rememberSaveable { mutableStateOf<Long?>(null) }
    val scope = rememberCoroutineScope()
    val context = LocalContext.current

    LaunchedEffect(id, reload) {
        try {
            work = client.work(id)
            if (status == "Loading…") status = null
        } catch (e: Exception) {
            status = "Could not load: ${e.message}"
            isError = true
        }
    }

    val photoFile = remember { File(File(context.cacheDir, "shared").apply { mkdirs() }, "camera.jpg") }
    val takePicture = rememberLauncherForActivityResult(ActivityResultContracts.TakePicture()) { saved ->
        val copyId = photoCopy
        if (!saved || copyId == null) return@rememberLauncherForActivityResult
        scope.launch {
            status = "Uploading photo…"
            isError = false
            try {
                val bytes = withContext(Dispatchers.IO) { photoFile.readBytes() }
                client.uploadPhoto(copyId, bytes, "image/jpeg", null)
                status = "Photo added."
                reload++
            } catch (e: Exception) {
                status = "Photo upload failed: ${e.message}"
                isError = true
            }
        }
    }

    val current = work
    val schema = schemas.firstOrNull { it.key == current?.category }
    Scaffold(
        topBar = {
            TopAppBar(
                title = { Text(current?.title ?: "Title") },
                navigationIcon = { TextButton(onClick = onBack) { Text("Back") } },
            )
        },
    ) { padding ->
        Column(
            Modifier
                .fillMaxSize()
                .padding(padding)
                .verticalScroll(rememberScrollState())
                .padding(16.dp),
            verticalArrangement = Gap,
        ) {
            Status(status, isError)
            if (current == null) return@Column
            Heading(current.title + (current.year?.let { " ($it)" } ?: ""), large = true)
            schema?.let { Text(it.label, style = MaterialTheme.typography.bodyLarge) }
            current.acceptedCover?.let { cover ->
                RemoteImage(client, "/covers/${cover.id}/data", "Cover of ${current.title}")
            }
            schema?.work_fields?.filter { it.key != "title" && it.key != "year" }?.forEach { field ->
                Labels.value(field, workValue(current, field.key))?.let { LabelledValue(field.label, it) }
            }

            Heading("Copies you own (${current.copies.size})")
            current.copies.forEachIndexed { index, copy ->
                HorizontalDivider()
                Heading("Copy ${index + 1}: ${Labels.copySummary(schema, copy)}")
                schema?.copy_fields?.filter { it.key != "format" }?.forEach { field ->
                    Labels.value(field, copyValue(copy, field.key))?.let { LabelledValue(field.label, it) }
                }
                copy.photos.forEachIndexed { n, photo ->
                    RemoteImage(
                        client,
                        "/photos/${photo.id}/data",
                        photo.alt_text ?: "Photo ${n + 1} of copy ${index + 1} of ${current.title}",
                    )
                }
                OutlinedButton(
                    onClick = {
                        photoCopy = copy.id
                        val uri: Uri = FileProvider.getUriForFile(context, context.packageName + ".files", photoFile)
                        takePicture.launch(uri)
                    },
                    modifier = Modifier.fillMaxWidth(),
                ) { Text("Take a photo of copy ${index + 1}") }
            }
            HorizontalDivider()
            OutlinedButton(onClick = onAddCopy, modifier = Modifier.fillMaxWidth()) { Text("Add another copy or format") }
            OutlinedButton(onClick = { confirmDelete = true }, modifier = Modifier.fillMaxWidth()) { Text("Delete this title") }
        }
    }

    if (confirmDelete && current != null) {
        AlertDialog(
            onDismissRequest = { confirmDelete = false },
            title = { Text("Delete “${current.title}”?") },
            text = { Text("This permanently deletes the title with its ${current.copies.size} copies and their photos.") },
            confirmButton = {
                TextButton(onClick = {
                    confirmDelete = false
                    scope.launch {
                        try {
                            client.deleteWork(current.id)
                            onDeleted()
                        } catch (e: Exception) {
                            status = "Could not delete: ${e.message}"
                            isError = true
                        }
                    }
                }) { Text("Delete") }
            },
            dismissButton = { TextButton(onClick = { confirmDelete = false }) { Text("Keep it") } },
        )
    }
}

@Composable
fun LabelledValue(label: String, value: String) {
    // Read as one item: "Directors, Ridley Scott".
    Column(Modifier.fillMaxWidth().semantics(mergeDescendants = true) {}) {
        Text(label, style = MaterialTheme.typography.labelLarge)
        Text(value, style = MaterialTheme.typography.bodyLarge)
    }
}

@Composable
fun RemoteImage(client: ApiClient, path: String, description: String) {
    var bitmap by remember(path) { mutableStateOf<ImageBitmap?>(null) }
    LaunchedEffect(path) {
        bitmap = runCatching {
            val bytes = client.imageBytes(path)
            withContext(Dispatchers.Default) { BitmapFactory.decodeByteArray(bytes, 0, bytes.size)?.asImageBitmap() }
        }.getOrNull()
    }
    val image = bitmap
    if (image == null) {
        Text(description, style = MaterialTheme.typography.bodyMedium)
    } else {
        Image(
            bitmap = image,
            contentDescription = description,
            contentScale = ContentScale.Fit,
            modifier = Modifier.fillMaxWidth().heightIn(max = 360.dp),
        )
    }
}
