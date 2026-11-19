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

@file:Suppress("PackageName")

package com.google.aetherux.render

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.Card
import androidx.compose.material3.CardDefaults
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp

/**
 * In-viewport non-blocking dialog overlay rendered on untrusted routes when a dialog/alert/confirm
 * action is triggered. Constrained within the Aether viewport and prominently badged.
 */
@Composable
fun UntrustedDialogOverlay(dialog: AetherHostState.DialogModel, onDismiss: () -> Unit) {
  Box(
    modifier = Modifier.fillMaxSize().background(Color(0x66000000)).clickable(onClick = onDismiss),
    contentAlignment = Alignment.Center,
  ) {
    Card(
      modifier =
        Modifier.fillMaxWidth(0.9f)
          .clickable(enabled = false, onClick = {})
          .border(1.5.dp, Color(0xFFFFB300), RoundedCornerShape(12.dp)),
      colors = CardDefaults.cardColors(containerColor = Color(0xFFFFFBEB)),
      shape = RoundedCornerShape(12.dp),
    ) {
      Column(modifier = Modifier.padding(16.dp)) {
        Row(
          verticalAlignment = Alignment.CenterVertically,
          modifier = Modifier.padding(bottom = 8.dp),
        ) {
          Text(
            text = "🛡️ Untrusted Route Notice",
            fontSize = 14.sp,
            fontWeight = FontWeight.Bold,
            color = Color(0xFFB45309),
          )
        }
        if (dialog.title.isNotEmpty() && dialog.title != "Alert" && dialog.title != "Confirm") {
          Text(
            text = dialog.title,
            fontSize = 16.sp,
            fontWeight = FontWeight.Bold,
            color = Color(0xFF1F2937),
            modifier = Modifier.padding(bottom = 4.dp),
          )
        }
        Text(
          text = dialog.message,
          fontSize = 14.sp,
          color = Color(0xFF374151),
          modifier = Modifier.padding(bottom = 16.dp),
        )
        Row(horizontalArrangement = Arrangement.End, modifier = Modifier.fillMaxWidth()) {
          if (dialog.buttons.isEmpty()) {
            Button(
              onClick = onDismiss,
              colors =
                ButtonDefaults.buttonColors(
                  containerColor = Color(0xFFB45309),
                  contentColor = Color.White,
                ),
            ) {
              Text("Dismiss")
            }
          } else {
            // Material 3 dialog action ordering: non-primary (Cancel) on the left,
            // primary (OK, SemiBold) on the right (Arrangement.End).
            val orderedButtons = dialog.buttons.sortedBy { it.isPrimary }
            for (btn in orderedButtons) {
              TextButton(onClick = onDismiss, modifier = Modifier.padding(start = 8.dp)) {
                Text(
                  text = btn.text,
                  fontWeight = if (btn.isPrimary) FontWeight.SemiBold else FontWeight.Normal,
                )
              }
            }
          }
        }
      }
    }
  }
}

/**
 * Standard fall-back error Composable displayed when the Boa sandbox experiences an OOM, execution
 * timeout, or critical script evaluation crash. Fully customizable by enclosing apps.
 */
@Composable
fun DefaultErrorContent(error: ViewportError, onRetry: () -> Unit) {
  Box(
    modifier =
      Modifier.fillMaxSize()
        .background(Color(0xFFFFEBEE)) // Light red background
        .padding(16.dp),
    contentAlignment = Alignment.Center,
  ) {
    Column(
      horizontalAlignment = Alignment.CenterHorizontally,
      verticalArrangement = Arrangement.Center,
    ) {
      val icon =
        when (error.type) {
          ViewportErrorType.SANDBOX_OOM -> "⚠️"
          ViewportErrorType.SANDBOX_TIMEOUT -> "⏱️"
          else -> "❌"
        }
      val title =
        when (error.type) {
          ViewportErrorType.SANDBOX_OOM -> "Sandbox Out of Memory"
          ViewportErrorType.SANDBOX_TIMEOUT -> "Sandbox Execution Timeout"
          ViewportErrorType.SANDBOX_SCRIPT_ERROR -> "Sandbox Script Error"
          else -> "Rendering Engine Error"
        }

      Text(text = icon, fontSize = 48.sp, modifier = Modifier.padding(bottom = 8.dp))

      Text(
        text = title,
        fontSize = 18.sp,
        fontWeight = FontWeight.Bold,
        color = Color(0xFFC62828), // Dark red text
        modifier = Modifier.padding(bottom = 8.dp),
      )

      Text(
        text = error.message,
        fontSize = 14.sp,
        color = Color(0xFFD32F2F),
        modifier = Modifier.padding(bottom = 24.dp),
        maxLines = 5,
        textAlign = TextAlign.Center,
      )

      Button(
        onClick = onRetry,
        colors =
          ButtonDefaults.buttonColors(
            containerColor = Color(0xFFD32F2F),
            contentColor = Color.White,
          ),
      ) {
        Text("Retry Execution")
      }
    }
  }
}
