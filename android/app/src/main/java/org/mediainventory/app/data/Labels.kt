package org.mediainventory.app.data

import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonNull
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.booleanOrNull
import kotlinx.serialization.json.contentOrNull

/** Turning schema keys and values into words people read. */
object Labels {
    fun option(field: FieldSchema?, value: String): String =
        field?.kind?.options?.firstOrNull { it.value == value }?.label ?: value

    fun copySummary(schema: CategorySchema?, copy: Copy): String {
        val formatField = schema?.copy_fields?.firstOrNull { it.key == "format" }
        val storeField = schema?.copy_fields?.firstOrNull { it.key == "storefront" }
        return buildString {
            append(option(formatField, copy.format))
            copy.platform?.let { append(", ").append(it) }
            copy.storefront?.let { append(" (").append(option(storeField, it)).append(")") }
        }
    }

    /** A field value as text, or null when empty. */
    fun value(field: FieldSchema, raw: JsonElement?): String? = when (raw) {
        null, JsonNull -> null
        is JsonArray -> raw.mapNotNull { (it as? JsonPrimitive)?.contentOrNull }.joinToString(", ").ifEmpty { null }
        is JsonPrimitive -> when {
            field.kind.type == "flag" -> if (raw.booleanOrNull == true) "Yes" else null
            field.kind.options.isNotEmpty() -> option(field, raw.content)
            else -> raw.contentOrNull?.ifBlank { null }
        }
        else -> raw.toString()
    }
}
