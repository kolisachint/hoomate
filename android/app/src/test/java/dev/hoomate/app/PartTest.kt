package dev.hoomate.app

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class PartTest {
    @Test
    fun aVideoAsksForParts() {
        assertEquals(0..99, part("bytes=0-99", 500))
        assertEquals(400..499, part("bytes=400-", 500))
        assertEquals(490..499, part("bytes=-10", 500))
        assertEquals(0..499, part("bytes=-900", 500))
        assertEquals(10..499, part("bytes=10-9999", 500))
    }

    @Test
    fun anythingElseGetsTheWholeFile() {
        for (asked in listOf(null, "", "bytes=", "bytes=a-b", "bytes=9-3", "bytes=0-1,5-6", "bytes=500-")) assertNull(asked, part(asked, 500))
        assertNull(part("bytes=0-1", 0))
    }

    @Test
    fun aBigPictureIsReadSmaller() {
        assertEquals(1, sampled(4096, 3000))
        assertEquals(2, sampled(4097, 3000))
        assertEquals(4, sampled(3000, 12000))
    }
}
