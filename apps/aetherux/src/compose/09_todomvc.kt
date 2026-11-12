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

@file:Suppress("WildcardImport")

package demo.compose

import com.google.aetherux.dsl.*
import com.google.aetherux.styles.*

@Screen(
  title = "Lesson 9: TodoMVC application",
  description =
    "Full-featured TodoMVC implementation with persistent storage and state transitions in Aether.",
)
@Composable
fun TodoMvcScreen() {
  Column(
    modifier =
      Modifier.id("root_scope")
        .tutorialScreenContainer()
        .padding(0.dp)
        .background(AetherTheme.colors.surface)
        .fillMaxSize()
  ) {
    TutorialHeader(prevPath = "08_rich_third_party_views", nextPath = "10_device_integrations")

    var todoList by
      rememberStorageState(
        "todoList",
        listOf(
          mapOf("id" to "todo_1", "text" to "Learn Aether fundamentals", "completed" to false),
          mapOf("id" to "todo_2", "text" to "Deploy dev server on Cloudtop", "completed" to true),
          mapOf("id" to "todo_3", "text" to "Verify hot reload sync", "completed" to false),
        ),
      )
    var filter by remember { mutableStateOf("all") }
    var todoInput by remember { mutableStateOf("") }

    val activeTodos = todoList.filter { t -> !t.completed }
    val completedTodos = todoList.filter { t -> t.completed }
    val filteredTodos =
      if (filter == "active") activeTodos
      else if (filter == "completed") completedTodos else todoList

    Column(
      verticalArrangement = Arrangement.spacedBy(16.dp),
      modifier = Modifier.padding(16.dp).fillMaxSize().weight(1.0f),
    ) {
      // Lesson Intro Card
      Column(
        verticalArrangement = Arrangement.spacedBy(8.dp),
        modifier =
          Modifier.padding(16.dp)
            .background(AetherTheme.colors.surface, RoundedCornerShape(12.dp))
            .border(1.dp, AetherTheme.colors.border, RoundedCornerShape(12.dp)),
      ) {
        Text(
          text = "Lesson 9: TodoMVC application",
          modifier = Modifier.tutorialTitleLarge().a11yHeadingLevel(1),
        )
        Text(
          text =
            "Build a stateful TodoMVC application that demonstrates dynamic lists, local state updates, item filters, storage persistence, and badge counts using React Native components and zero-copy StyleSheet extraction.",
          modifier = Modifier.tutorialBodyMedium().paragraph(),
        )
      }

      Box(
        modifier =
          Modifier.background(AetherTheme.colors.surface, RoundedCornerShape(12.dp))
            .padding(10.dp)
            .border(1.dp, AetherTheme.colors.border, RoundedCornerShape(12.dp))
            .fillMaxWidth()
      ) {
        Row(
          modifier = Modifier.fillMaxWidth(),
          horizontalArrangement = Arrangement.spacedBy(8.dp),
          verticalAlignment = Alignment.CenterVertically,
        ) {
          OutlinedTextField(
            value = todoInput,
            onValueChange = { todoInput = it },
            placeholder = { Text("What needs to be done? (Max 24 tasks)") },
            singleLine = true,
            onKeyDown = {
              if (todoInput != "" && todoList.size < 24) {
                todoList =
                  todoList +
                    listOf(
                      mapOf(
                        "id" to "todo_${todoList.size + 1}",
                        "text" to todoInput,
                        "completed" to false,
                      )
                    )
              }
              todoInput = ""
            },
            modifier = Modifier.id("todo_main_input").weight(1.0f).flexShrink(1.0f),
          )
        }
      }

      Column(
        verticalArrangement = Arrangement.spacedBy(10.dp),
        modifier = Modifier.weight(1.0f).fillMaxWidth().verticalScroll(rememberScrollState()),
      ) {
        LazyColumn {
          items(filteredTodos, key = { it.id }) { item ->
            Box(
              modifier =
                Modifier.id("todo_item_box")
                  .background(AetherTheme.colors.surface, RoundedCornerShape(8.dp))
                  .padding(14.dp)
                  .border(1.dp, AetherTheme.colors.border, RoundedCornerShape(8.dp))
                  .fillMaxWidth()
                  .className("todo-row")
            ) {
              Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.spacedBy(12.dp),
                verticalAlignment = Alignment.CenterVertically,
              ) {
                Checkbox(
                  checked = item.completed,
                  onCheckedChange = {
                    todoList =
                      todoList.map { t ->
                        if (t.id == item.id)
                          mapOf("id" to t.id, "text" to t.text, "completed" to !t.completed)
                        else t
                      }
                  },
                  modifier = Modifier.id("todo_checkbox").a11yLabel("Toggle todo item"),
                )

                Box(modifier = Modifier.id("todo_text_container").weight(1.0f)) {
                  Text(
                    text = item.text,
                    fontSize = 16.sp,
                    color =
                      if (item.completed) AetherTheme.colors.textMuted else AetherTheme.colors.text,
                    textDecoration =
                      if (item.completed) TextDecoration.LineThrough else TextDecoration.None,
                    modifier = Modifier.id("todo_text"),
                  )
                }

                Box(
                  modifier =
                    Modifier.id("btn_delete_todo")
                      .padding(6.dp)
                      .background(Color.Transparent, RoundedCornerShape(6.dp))
                      .className("trash-btn clickable")
                      .a11yRole("button")
                      .a11yLabel("Delete todo item")
                      .clickable { todoList = todoList.filter { t -> t.id != item.id } }
                ) {
                  Image(
                    url =
                      "https://fonts.gstatic.com/s/i/short-term/release/googlesymbols/delete/default/24px.svg",
                    alt = "",
                    modifier = Modifier.size(20.dp).a11yHidden(true),
                  )
                }
              }
            }
          }
        }
      }

      if (todoList.size > 0) {
        Column(
          verticalArrangement = Arrangement.spacedBy(2.dp),
          modifier =
            Modifier.id("todo_footer")
              .background(AetherTheme.colors.surface, RoundedCornerShape(12.dp))
              .padding(horizontal = 8.dp, vertical = 4.dp)
              .border(1.dp, AetherTheme.colors.border, RoundedCornerShape(12.dp))
              .fillMaxWidth(),
        ) {
          Box(
            modifier =
              Modifier.fillMaxWidth()
                .padding(bottom = 4.dp)
                .borderBottom(1.dp, AetherTheme.colors.border)
          ) {
            val activeCount = activeTodos.size
            Text(
              text = "${activeCount} ${if (activeCount == 1) "item" else "items"} left",
              color = AetherTheme.colors.textMuted,
              fontSize = 12.sp,
              fontWeight = FontWeight.Medium,
              modifier = Modifier.id("lbl_items_left"),
            )
          }

          Row(
            horizontalArrangement = Arrangement.spacedBy(6.dp),
            verticalAlignment = Alignment.CenterVertically,
            modifier = Modifier.fillMaxWidth().padding(0.dp).flexWrap("wrap"),
          ) {
            Row(
              horizontalArrangement = Arrangement.spacedBy(6.dp),
              modifier = Modifier.flexWrap("wrap"),
            ) {
              Button(
                onClick = { filter = "all" },
                id = "btn_filter_all",
                variant = if (filter == "all") ComponentVariant.Primary else ComponentVariant.Ghost,
                size = ComponentSize.ExtraSmall,
              ) {
                Text("All")
              }

              Button(
                onClick = { filter = "active" },
                id = "btn_filter_active",
                variant =
                  if (filter == "active") ComponentVariant.Primary else ComponentVariant.Ghost,
                size = ComponentSize.ExtraSmall,
              ) {
                Text("Active")
              }

              Button(
                onClick = { filter = "completed" },
                id = "btn_filter_completed",
                variant =
                  if (filter == "completed") ComponentVariant.Primary else ComponentVariant.Ghost,
                size = ComponentSize.ExtraSmall,
              ) {
                Text("Completed")
              }
            }

            Spacer(modifier = Modifier.weight(1.0f))

            Button(
              onClick = { todoList = activeTodos },
              id = "btn_clear_completed",
              variant = ComponentVariant.Ghost,
              size = ComponentSize.ExtraSmall,
              disabled = completedTodos.size == 0,
              modifier = Modifier.color(AetherTheme.colors.error),
            ) {
              Text("Clear completed")
            }
          }
        }
      }
    }
  }
}
