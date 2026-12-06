package org.mediainventory.app.data

import java.io.IOException
import java.io.OutputStream
import java.net.HttpURLConnection
import java.net.URI
import java.net.URLEncoder
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.contentOrNull
import kotlinx.serialization.json.decodeFromJsonElement
import kotlinx.serialization.json.int
import kotlinx.serialization.json.jsonArray
import kotlinx.serialization.json.jsonPrimitive

/** A failed request, with the server's message and any per-field errors. */
class ApiException(
    val status: Int,
    override val message: String,
    val fieldErrors: List<FieldError> = emptyList(),
) : IOException(message)

/**
 * A small client for a Media Inventory server's /api/v1, using only the
 * platform's HttpURLConnection. All calls run on the IO dispatcher.
 */
class ApiClient(baseUrl: String, private val token: String) {
    val base: String = normalizeBase(baseUrl)

    private val json = Json { ignoreUnknownKeys = true; explicitNulls = false }

    suspend fun meta(): Meta = get("/meta")

    suspend fun categories(): Categories = get("/categories")

    suspend fun works(query: String = "", category: String? = null, limit: Int = 200): WorkPage {
        val params = buildList {
            if (query.isNotBlank()) add("q=" + enc(query))
            if (category != null) add("category=" + enc(category))
            add("limit=$limit")
        }
        return get("/works?" + params.joinToString("&"))
    }

    suspend fun work(id: Long): Work = get("/works/$id")

    suspend fun createWork(body: JsonObject): Work = send("POST", "/works", body)

    suspend fun addCopy(workId: Long, body: JsonObject): Copy = send("POST", "/works/$workId/copies", body)

    suspend fun deleteWork(id: Long) {
        request("DELETE", "/works/$id", null, null)
    }

    suspend fun uploadPhoto(copyId: Long, bytes: ByteArray, contentType: String, alt: String?): Photo {
        val path = "/copies/$copyId/photos" + (if (alt.isNullOrBlank()) "" else "?alt=" + enc(alt))
        return json.decodeFromString(String(request("POST", path, bytes, contentType)))
    }

    suspend fun imageBytes(path: String): ByteArray = request("GET", path, null, null)

    /** Streams the portable archive into [out]. */
    suspend fun export(out: OutputStream) = withContext(Dispatchers.IO) {
        val connection = open("GET", "/export")
        try {
            check(connection)
            connection.inputStream.use { it.copyTo(out) }
        } finally {
            connection.disconnect()
        }
    }

    private suspend inline fun <reified T> get(path: String): T =
        json.decodeFromString(String(request("GET", path, null, null)))

    private suspend inline fun <reified T> send(method: String, path: String, body: JsonObject): T =
        json.decodeFromString(String(request(method, path, body.toString().toByteArray(), "application/json")))

    private fun open(method: String, path: String): HttpURLConnection {
        val connection = URI(base + "/api/v1" + path).toURL().openConnection() as HttpURLConnection
        connection.requestMethod = method
        connection.connectTimeout = 15_000
        connection.readTimeout = 60_000
        connection.setRequestProperty("Accept", "application/json")
        if (token.isNotEmpty()) connection.setRequestProperty("Authorization", "Bearer $token")
        return connection
    }

    private suspend fun request(method: String, path: String, body: ByteArray?, contentType: String?): ByteArray =
        withContext(Dispatchers.IO) {
            val connection = open(method, path)
            try {
                if (body != null) {
                    connection.doOutput = true
                    connection.setRequestProperty("Content-Type", contentType ?: "application/octet-stream")
                    connection.setFixedLengthStreamingMode(body.size)
                    connection.outputStream.use { it.write(body) }
                }
                check(connection)
                if (connection.responseCode == 204) ByteArray(0) else connection.inputStream.use { it.readBytes() }
            } finally {
                connection.disconnect()
            }
        }

    private fun check(connection: HttpURLConnection) {
        val status = connection.responseCode
        if (status in 200..299) return
        val text = connection.errorStream?.use { String(it.readBytes()) }.orEmpty()
        throw problem(status, text)
    }

    internal fun problem(status: Int, text: String): ApiException {
        val body = runCatching { json.parseToJsonElement(text) as JsonObject }.getOrNull()
        val detail = body?.get("detail")?.jsonPrimitive?.contentOrNull
            ?: body?.get("title")?.jsonPrimitive?.contentOrNull
            ?: "The server answered $status"
        val errors = body?.get("errors")?.let { e ->
            runCatching { e.jsonArray.map { json.decodeFromJsonElement<FieldError>(it) } }.getOrNull()
        }.orEmpty()
        val message = when (status) {
            401 -> "The token was not accepted. Check it or create a new one in the server's settings."
            403 -> "This token cannot make changes. $detail"
            404 -> "Not found. It may have been deleted."
            412 -> "Someone else changed this. Reload and try again."
            else -> detail
        }
        return ApiException(status, message, errors)
    }

    companion object {
        fun normalizeBase(url: String): String {
            var base = url.trim().trimEnd('/')
            if (!base.startsWith("http://") && !base.startsWith("https://")) base = "https://$base"
            return base.removeSuffix("/api/v1")
        }

        private fun enc(value: String) = URLEncoder.encode(value, "UTF-8")

        /** The API version a server reports, or null if it is not a Media Inventory server. */
        fun apiVersion(meta: JsonElement): Int? =
            runCatching { (meta as JsonObject)["api_version"]?.jsonPrimitive?.int }.getOrNull()
    }
}
