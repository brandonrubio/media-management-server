package org.mediainventory.app

import com.sun.net.httpserver.HttpServer
import java.net.InetSocketAddress
import kotlinx.coroutines.runBlocking
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Assert.fail
import org.junit.Before
import org.junit.Test
import org.mediainventory.app.data.ApiClient
import org.mediainventory.app.data.ApiException
import org.mediainventory.app.data.FieldError
import org.mediainventory.app.data.FieldKind
import org.mediainventory.app.data.FieldSchema
import org.mediainventory.app.data.Labels
import org.mediainventory.app.data.Option
import org.mediainventory.app.ui.fieldsToJson
import org.mediainventory.app.ui.isFieldVisible
import org.mediainventory.app.ui.formErrorKey

/** Talks to a tiny local HTTP server, so no emulator or network is needed. */
class ApiClientTest {
    private lateinit var server: HttpServer
    private val seen = mutableListOf<String>()

    @Before
    fun start() {
        server = HttpServer.create(InetSocketAddress("127.0.0.1", 0), 0)
        server.createContext("/") { exchange ->
            val auth = exchange.requestHeaders.getFirst("Authorization").orEmpty()
            val body = exchange.requestBody.readBytes().decodeToString()
            seen += "${exchange.requestMethod} ${exchange.requestURI} $auth $body".trim()
            val (status, json) = when ("${exchange.requestMethod} ${exchange.requestURI.path}") {
                "GET /api/v1/meta" -> 200 to """{"name":"Media Inventory","version":"0.2.0","api_version":1,"extra":true}"""
                "GET /api/v1/works" -> 200 to """{"items":[{"id":1,"category":"film_tv","title":"Blade Runner","year":1982,
                    "copies":[{"id":5,"work_id":1,"format":"uhd_blu_ray","photos":[]}]}],"total":1}"""
                "POST /api/v1/works" -> 422 to """{"title":"Invalid data","status":422,"detail":"title: Enter a title",
                    "errors":[{"field":"title","message":"Enter a title"},{"field":"copies[0].format","message":"Choose a format"}]}"""
                "DELETE /api/v1/works/1" -> 204 to ""
                else -> 404 to """{"title":"Not found","status":404}"""
            }
            val bytes = json.toByteArray()
            exchange.responseHeaders.add("Content-Type", if (status >= 400) "application/problem+json" else "application/json")
            exchange.sendResponseHeaders(status, if (bytes.isEmpty()) -1 else bytes.size.toLong())
            if (bytes.isNotEmpty()) exchange.responseBody.use { it.write(bytes) } else exchange.close()
        }
        server.start()
    }

    @After
    fun stop() = server.stop(0)

    private fun client() = ApiClient("http://127.0.0.1:${server.address.port}/", "secret")

    @Test
    fun readsMetaAndSendsToken() = runBlocking {
        val meta = client().meta()
        assertEquals(1, meta.api_version)
        assertTrue(seen.single().contains("Bearer secret"))
    }

    @Test
    fun listsWorksWithQuery() = runBlocking {
        val page = client().works("blade runner", "film_tv")
        assertEquals("Blade Runner", page.items.single().title)
        assertEquals("uhd_blu_ray", page.items.single().copies.single().format)
        assertTrue(seen.single().startsWith("GET /api/v1/works?q=blade+runner&category=film_tv"))
    }

    @Test
    fun validationErrorsCarryFields() = runBlocking {
        try {
            client().createWork(JsonObject(mapOf("category" to JsonPrimitive("film_tv"))))
            fail("expected an error")
        } catch (e: ApiException) {
            assertEquals(422, e.status)
            assertEquals(listOf("title", "copies[0].format"), e.fieldErrors.map { it.field })
        }
    }

    @Test
    fun notFoundHasPlainMessage() = runBlocking {
        try {
            client().work(99)
            fail("expected an error")
        } catch (e: ApiException) {
            assertEquals(404, e.status)
            assertTrue(e.message.startsWith("Not found"))
        }
    }

    @Test
    fun deleteAcceptsNoContent() = runBlocking {
        client().deleteWork(1)
        assertEquals("DELETE /api/v1/works/1 Bearer secret", seen.single())
    }

    @Test
    fun normalizesServerAddress() {
        assertEquals("https://media.example", ApiClient.normalizeBase(" media.example/api/v1/ "))
        assertEquals("http://10.0.2.2:8080", ApiClient.normalizeBase("http://10.0.2.2:8080/"))
    }
}

class FormTest {
    private fun field(key: String, type: String, options: List<Option> = emptyList()) =
        FieldSchema(key = key, label = key, kind = FieldKind(type, options))

    @Test
    fun buildsJsonFromTypedValues() {
        val fields = listOf(field("title", "text"), field("year", "year"), field("genres", "list"), field("sdh", "flag"), field("notes", "long_text"))
        val json = fieldsToJson(fields, mapOf("title" to " Alien ", "year" to "1979", "genres" to "Horror, Sci-fi,", "sdh" to "true", "notes" to "  "))
        assertEquals(JsonPrimitive("Alien"), json["title"])
        assertEquals(JsonPrimitive(1979L), json["year"])
        assertEquals(JsonArray(listOf(JsonPrimitive("Horror"), JsonPrimitive("Sci-fi"))), json["genres"])
        assertEquals(JsonPrimitive(true), json["sdh"])
        assertNull(json["notes"])
    }

    @Test
    fun mapsErrorKeysToForm() {
        assertEquals("work.title", formErrorKey(FieldError("title", "x"), addingCopy = false))
        assertEquals("copy.format", formErrorKey(FieldError("copies[0].format", "x"), addingCopy = false))
        assertEquals("copy.format", formErrorKey(FieldError("format", "x"), addingCopy = true))
    }

    @Test
    fun dependentFieldsFollowTheirChoiceOrFlag() {
        val season = field("season", "number").copy(depends_on = "contents", depends_values = listOf("season", "season_part"))
        val seriesNumber = field("series_number", "text").copy(depends_on = "is_series")
        val all = listOf(field("contents", "choice"), season, seriesNumber)
        assertTrue(isFieldVisible(season, all, mapOf("contents" to "season_part")))
        assertFalse(isFieldVisible(season, all, mapOf("contents" to "complete_series")))
        assertFalse(isFieldVisible(season, all, emptyMap()))
        assertTrue(isFieldVisible(seriesNumber, all, mapOf("is_series" to "true")))
        assertFalse(isFieldVisible(seriesNumber, all, mapOf("is_series" to "false")))
    }

    @Test
    fun labelsUseOptionText() {
        val format = field("format", "choice", listOf(Option("dvd", "DVD")))
        assertEquals("DVD", Labels.value(format, JsonPrimitive("dvd")))
        assertNull(Labels.value(field("sdh", "flag"), JsonPrimitive(false)))
        assertEquals("A, B", Labels.value(field("cast", "list"), JsonArray(listOf(JsonPrimitive("A"), JsonPrimitive("B")))))
    }
}
