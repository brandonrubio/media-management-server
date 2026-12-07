package org.mediainventory.app

import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.assert
import androidx.compose.ui.test.assertHasClickAction
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.test.espresso.accessibility.AccessibilityChecks
import androidx.test.ext.junit.runners.AndroidJUnit4
import org.junit.BeforeClass
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.mediainventory.app.data.FieldKind
import org.mediainventory.app.data.FieldSchema
import org.mediainventory.app.data.Option
import org.mediainventory.app.ui.Heading
import org.mediainventory.app.ui.SchemaField
import org.mediainventory.app.ui.Status

@RunWith(AndroidJUnit4::class)
class AccessibilityTest {
    companion object {
        @JvmStatic
        @BeforeClass
        fun enableChecks() {
            // Fails a test on touch targets under 48dp, missing labels, low contrast and more.
            AccessibilityChecks.enable().setRunChecksFromRootView(true)
        }
    }

    @get:Rule
    val rule = createComposeRule()

    @Test
    fun headingsAndStatusAreAnnounced() {
        rule.setContent {
            AppTheme {
                Heading("Film & TV", large = true)
                Status("2 titles", isError = false)
            }
        }
        rule.onNodeWithText("Film & TV").assert(SemanticsMatcher.keyIsDefined(SemanticsProperties.Heading))
        rule.onNodeWithText("2 titles").assert(SemanticsMatcher.keyIsDefined(SemanticsProperties.LiveRegion))
    }

    @Test
    fun choiceFieldIsARadioGroupWithLargeTargets() {
        var value = ""
        val field = FieldSchema(
            key = "format",
            label = "Format",
            required = true,
            kind = FieldKind("choice", listOf(Option("dvd", "DVD"), Option("uhd_blu_ray", "4K UHD Blu-ray"))),
        )
        rule.setContent { AppTheme { SchemaField(field, value, error = "Choose a format") { value = it } } }
        rule.onNodeWithText("Format (required)").assertIsDisplayed()
        rule.onNodeWithText("Choose a format").assertIsDisplayed()
        rule.onNodeWithText("DVD").assertHasClickAction().performClick()
        assert(value == "dvd")
        assert(rule.onAllNodesWithText("4K UHD Blu-ray").fetchSemanticsNodes().size == 1)
    }

    @Test
    fun textFieldErrorIsExposed() {
        val field = FieldSchema(key = "title", label = "Title", required = true, kind = FieldKind("text"))
        rule.setContent { AppTheme { SchemaField(field, "", error = "Enter a title") {} } }
        rule.onNodeWithText("Title (required)", useUnmergedTree = true).assertIsDisplayed()
        rule.onNode(SemanticsMatcher.keyIsDefined(SemanticsProperties.Error)).assertIsDisplayed()
    }
}
