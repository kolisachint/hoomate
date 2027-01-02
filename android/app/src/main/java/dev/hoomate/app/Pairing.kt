package dev.hoomate.app

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.unit.dp

/** The first screen: the line that `hoomate pair` prints on the laptop. */
@Composable
fun PairingView() {
    val store = LocalStore.current
    var line by rememberSaveable { mutableStateOf("") }
    var problem by rememberSaveable { mutableStateOf("") }
    LaunchedEffect(store.offered) {
        line = store.offered ?: return@LaunchedEffect
        store.offered = null
        problem = ""
    }
    fun connect() {
        problem = store.pair(line).orEmpty()
    }
    Box(Modifier.fillMaxSize().safeDrawingPadding(), Alignment.Center) {
        Column(
            Modifier.verticalScroll(rememberScrollState()).widthIn(max = 480.dp).padding(24.dp),
            Arrangement.spacedBy(16.dp),
        ) {
            Owl(72.dp)
            Words("Pair with your laptop", Type.large)
            Words("Run hoomate pair on the laptop and paste its line here.", color = ink.muted)
            Box(Modifier.fillMaxWidth().card(if (problem.isEmpty()) ink.border else ink.red, 12.dp).padding(14.dp)) {
                WordsField(
                    line, "hoomate://host:7466?token=…", Modifier.fillMaxWidth().heightIn(min = 44.dp).tag("pair.field"), lines = 4,
                    style = Type.code, plain = true, done = ImeAction.Go, onDone = ::connect,
                ) {
                    line = it
                    problem = ""
                }
            }
            if (problem.isNotEmpty()) Words(problem, Type.sub, ink.red, modifier = Modifier.tag("pair.problem"))
            // One button, for the next step.
            if (line.isBlank()) {
                WideButton("Paste", Modifier.fillMaxWidth(), Look.Main, "pair.paste") {
                    line = store.sys.pasted()?.trim().orEmpty()
                    if (line.isEmpty()) problem = "Nothing is copied yet."
                }
            } else {
                WideButton("Connect", Modifier.fillMaxWidth(), Look.Main, "pair.connect") { connect() }
            }
        }
    }
}
