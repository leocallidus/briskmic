package app.briskmic.android

import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import org.w3c.dom.Element
import java.io.File
import java.util.Locale
import javax.xml.parsers.DocumentBuilderFactory

class ResourceFormatAndTransportTest {
    private fun resourceFile(rel: String): File {
        val candidates = listOf(
            File("src/main/res/$rel"),
            File("app/src/main/res/$rel"),
            File("apps/android/app/src/main/res/$rel"),
        )
        return candidates.firstOrNull { it.exists() }
            ?: error("resource not found: $rel (cwd=${File("").absolutePath})")
    }

    private fun strings(rel: String): Map<String, String> {
        val doc = DocumentBuilderFactory.newInstance().newDocumentBuilder()
            .parse(resourceFile(rel))
        val nodes = doc.getElementsByTagName("string")
        val out = linkedMapOf<String, String>()
        for (i in 0 until nodes.length) {
            val el = nodes.item(i) as Element
            out[el.getAttribute("name")] = el.textContent
        }
        return out
    }

    /**
     * Android Resources.getString(id, args) runs java.util.Formatter on the
     * resource text. A trailing lone '%' in a translated unit (e.g. "%1$s %")
     * throws UnknownFormatConversionException at composition time, so every
     * '%' must be either "%%" or a positional %N$s / %N$d specifier.
     */
    private fun validateFormat(name: String, value: String) {
        val args = mutableListOf<Any>()
        var i = 0
        val text = value
        while (i < text.length) {
            if (text[i] != '%') {
                i++
                continue
            }
            if (i + 1 < text.length && text[i + 1] == '%') {
                i += 2
                continue
            }
            val start = i
            i++
            val digitsStart = i
            while (i < text.length && text[i].isDigit()) i++
            assertTrue("$name: invalid '%' at ${text.substring(start)}", i > digitsStart)
            assertTrue("$name: missing \$ at ${text.substring(start)}", i < text.length && text[i] == '$')
            i++
            assertTrue("$name: unsupported conversion at ${text.substring(start)}", i < text.length)
            val idx = text.substring(digitsStart, i - 1).toIntOrNull()
                ?: error("$name: bad positional index at ${text.substring(start)}")
            assertTrue("$name: positional index 0", idx >= 1)
            val conversion = text[i]
            assertTrue("$name: unsupported conversion '$conversion'", conversion == 's' || conversion == 'd')
            while (args.size < idx) args += 0
            args[idx - 1] = if (conversion == 'd') 1 else "x"
            i++
        }
        assertTrue("$name: format produced no arguments for placeholders", args.isNotEmpty() || !text.contains('%'))
        // This is exactly what Resources.getString(id, args) does on Android.
        String.format(Locale.US, text, *args.toTypedArray())
    }

    @Test
    fun allAndroidFormatStringsAreValidForResourcesGetString() {
        for (rel in listOf("values/strings.xml", "values-en/strings.xml")) {
            val map = strings(rel)
            assertTrue(map.size > 180)
            for ((name, value) in map) {
                if (value.contains('%')) validateFormat("$rel:$name", value)
            }
        }
    }

    @Test
    fun pctTextResourcesFormatAsLiteralPercent() {
        val ru = strings("values/strings.xml")
        val en = strings("values-en/strings.xml")
        assertEquals("0,00 %", String.format(Locale.US, ru.getValue("unit_pct"), "0,00"))
        assertEquals("0.00%", String.format(Locale.US, en.getValue("unit_pct"), "0.00"))
        assertEquals("12,34%", String.format(Locale.US, ru.getValue("unit_pct_en"), "12,34"))
        assertEquals("12.34%", String.format(Locale.US, en.getValue("unit_pct_en"), "12.34"))
    }

    @Test
    fun transportAcceptsSerdeNamesAndLegacyCodes() {
        assertEquals(1, parseTransport("usb_adb"))
        assertEquals(2, parseTransport("wifi_lan"))
        assertEquals(3, parseTransport("usb_network"))
        assertEquals(1, parseTransport(1))
        assertEquals(2, parseTransport(2L))
        assertEquals(3, parseTransport("3"))
        // Unknown or missing values keep the snapshot default and profile default.
        assertEquals(2, parseTransport(null))
        assertEquals(2, parseTransport("bogus"))
        assertEquals(2, parseTransport(0))
        assertEquals(2, parseTransport(4))
        assertEquals(0, parseTransport(null, 0))
    }
}
