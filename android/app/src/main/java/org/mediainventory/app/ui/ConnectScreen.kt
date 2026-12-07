package org.mediainventory.app.ui

import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Button
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.autofill.ContentType
import androidx.compose.ui.semantics.contentType
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.launch
import org.mediainventory.app.data.ApiClient
import org.mediainventory.app.data.CategorySchema

/** Connect to a server with its address and an API token. */
@Composable
fun ConnectScreen(onConnected: (server: String, token: String, ApiClient, List<CategorySchema>) -> Unit) {
    var server by rememberSaveable { mutableStateOf("") }
    var token by remember { mutableStateOf("") }
    var status by remember { mutableStateOf<String?>(null) }
    var busy by remember { mutableStateOf(false) }
    val scope = rememberCoroutineScope()

    Scaffold { padding ->
        Column(
            Modifier
                .fillMaxSize()
                .padding(padding)
                .imePadding()
                .verticalScroll(rememberScrollState())
                .padding(16.dp),
            verticalArrangement = Gap,
        ) {
            Heading("Connect to your Media Inventory", large = true)
            Text("Enter your server's address and an API token. Create a token on the server under Settings, API tokens. Choose Read and write to add titles from this phone.")
            OutlinedTextField(
                value = server,
                onValueChange = { server = it },
                label = { Text("Server address") },
                supportingText = { Text("For example https://media.example.com") },
                singleLine = true,
                keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Uri),
                modifier = Modifier.fillMaxWidth(),
            )
            OutlinedTextField(
                value = token,
                onValueChange = { token = it.trim() },
                label = { Text("API token") },
                supportingText = { Text("Paste it here. It is stored encrypted on this phone.") },
                singleLine = true,
                visualTransformation = PasswordVisualTransformation(),
                keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Password),
                modifier = Modifier.fillMaxWidth().semantics { contentType = ContentType.Password },
            )
            Button(
                enabled = !busy && server.isNotBlank(),
                onClick = {
                    busy = true
                    status = "Connecting…"
                    scope.launch {
                        val client = ApiClient(server, token)
                        status = try {
                            val meta = client.meta()
                            if (meta.api_version != 1) {
                                "This server speaks a different version (${meta.api_version}). Update the app or the server."
                            } else {
                                client.works(limit = 1)
                                onConnected(client.base, token, client, client.categories().items)
                                null
                            }
                        } catch (e: Exception) {
                            "Could not connect: ${e.message ?: "unknown error"}"
                        }
                        busy = false
                    }
                },
                modifier = Modifier.fillMaxWidth(),
            ) { Text("Connect") }
            Status(status, isError = status?.startsWith("Could not") == true || status?.startsWith("This server") == true)
        }
    }
}
