// Copyright 2026 Google LLC
//
// Licensed under the Apache License, Version 2.0 (the "License");
// you may not use this file except in compliance with the License.
// You may obtain a copy of the License at
//
//     http://www.apache.org/licenses/LICENSE-2.0
//
// Unless required by applicable law or agreed to in writing, software
// distributed under the License is distributed on an "AS IS" BASIS,
// WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
// See the License for the specific language governing permissions and
// limitations under the License.

package com.google.chartlive.example

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.text.input.rememberTextFieldState
import androidx.compose.foundation.text.input.setTextAndPlaceCursorAtEnd
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Button
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.unit.dp
import com.google.chartlive.compose.MermaidLive
import com.google.chartlive.mermaid.Diagnostic
import com.google.chartlive.mermaid.MermaidAIEditor
import com.google.chartlive.mermaid.MermaidModelProvider
import com.google.chartlive.mermaid.MermaidTheme
import kotlinx.coroutines.launch

/**
 * A "describe a diagram" screen: type a request, any model writes or edits the diagram, and
 * `MermaidLive` draws it. Pass your own [provider] (Gemini, an on-device model, ...); the sample
 * makes no network calls of its own. Host it with `setContent { MermaidLiveSample(provider) }`.
 */
@Composable
fun MermaidLiveSample(provider: MermaidModelProvider) {
  val code = rememberTextFieldState(SAMPLE)
  val request = rememberTextFieldState("")
  var status by remember { mutableStateOf("Tap a node, or describe a change.") }
  var diagnostics by remember { mutableStateOf<List<Diagnostic>>(emptyList()) }
  val editor = remember(provider) { MermaidAIEditor(provider) }
  val scope = rememberCoroutineScope()

  MaterialTheme {
    Column(
      Modifier.fillMaxSize().padding(16.dp).verticalScroll(rememberScrollState()),
      verticalArrangement = Arrangement.spacedBy(12.dp),
    ) {
      MermaidLive(
        code = code.text.toString(),
        modifier = Modifier.fillMaxWidth(),
        theme = MermaidTheme.AUTO,
        panZoom = true,
        onNodeClick = { hit -> status = "${hit.kind} ${hit.id}: ${hit.label}" },
        onError = { diagnostics = it },
        onRender = { diagnostics = it.diagnostics },
      )
      Text(status, style = MaterialTheme.typography.bodyMedium)
      Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        OutlinedTextField(
          state = request,
          label = { Text("Describe a change") },
          modifier = Modifier.weight(1f),
        )
        Button(
          onClick = {
            val currentCode = code.text.toString()
            val instruction = request.text.toString()
            scope.launch {
              status = "Asking the model…"
              val result = editor.edit(currentCode, instruction)
              if (result.applied) code.setTextAndPlaceCursorAtEnd(result.code)
              status = if (result.applied) "Updated." else "The model's diagram did not compile."
              diagnostics = result.diagnostics
            }
          }
        ) {
          Text("Edit")
        }
      }
      OutlinedTextField(
        state = code,
        label = { Text("Mermaid") },
        textStyle = MaterialTheme.typography.bodySmall.copy(fontFamily = FontFamily.Monospace),
        modifier = Modifier.fillMaxWidth(),
      )
      for (d in diagnostics) Text(d.toString(), style = MaterialTheme.typography.bodySmall)
    }
  }
}

private const val SAMPLE =
  "flowchart LR\n  A([Client]) -->|gRPC| B{Auth}\n  B -->|ok| C[(DB)]\n  B -->|no| D[Login]\n"
