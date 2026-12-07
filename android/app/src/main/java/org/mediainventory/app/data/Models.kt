package org.mediainventory.app.data

import kotlinx.serialization.Serializable
import kotlinx.serialization.json.JsonObject

/** Types matching the server's /api/v1 JSON. Unknown keys are ignored. */

@Serializable
data class Meta(val name: String, val version: String, val api_version: Int, val store: String = "")

@Serializable
data class Photo(
    val id: Long,
    val copy_id: Long,
    val content_type: String = "",
    val original_name: String? = null,
    val alt_text: String? = null,
)

@Serializable
data class Cover(val id: Long, val work_id: Long, val status: String, val source: String = "")

@Serializable
data class Copy(
    val id: Long,
    val work_id: Long,
    val format: String,
    val platform: String? = null,
    val storefront: String? = null,
    val edition: String? = null,
    val identifier: String? = null,
    val condition: String? = null,
    val location: String? = null,
    val acquired_on: String? = null,
    val notes: String? = null,
    val details: JsonObject = JsonObject(emptyMap()),
    val photos: List<Photo> = emptyList(),
    val version: Long = 1,
)

@Serializable
data class Work(
    val id: Long,
    val category: String,
    val title: String,
    val year: Int? = null,
    val creators: List<String> = emptyList(),
    val genres: List<String> = emptyList(),
    val notes: String? = null,
    val details: JsonObject = JsonObject(emptyMap()),
    val copies: List<Copy> = emptyList(),
    val covers: List<Cover> = emptyList(),
    val version: Long = 1,
) {
    val acceptedCover: Cover? get() = covers.lastOrNull { it.status == "accepted" }
}

@Serializable
data class WorkPage(val items: List<Work>, val total: Int = items.size, val next_cursor: String? = null)

@Serializable
data class FieldError(val field: String = "", val message: String)

@Serializable
data class Option(val value: String, val label: String)

@Serializable
data class FieldKind(
    val type: String,
    val options: List<Option> = emptyList(),
    val max_length: Int? = null,
)

@Serializable
data class FieldSchema(
    val key: String,
    val label: String,
    val required: Boolean = false,
    val hint: String? = null,
    val kind: FieldKind,
)

@Serializable
data class CategorySchema(
    val key: String,
    val label: String,
    val plural: String,
    val work_fields: List<FieldSchema>,
    val copy_fields: List<FieldSchema>,
)

@Serializable
data class Categories(val items: List<CategorySchema>)
