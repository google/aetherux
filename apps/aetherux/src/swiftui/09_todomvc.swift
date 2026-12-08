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

import SwiftUI

struct TodoEntry: Codable, Identifiable {
  let id: String
  var text: String
  var completed: Bool
}

let defaultTodos: [TodoEntry] = [
  TodoEntry(id: "todo_1", text: "Learn Aether fundamentals", completed: false),
  TodoEntry(id: "todo_2", text: "Deploy dev server on Cloudtop", completed: true),
  TodoEntry(id: "todo_3", text: "Verify hot reload sync", completed: false),
]

@Screen(
  title: "Lesson 9: TodoMVC application",
  description:
    "Full-featured TodoMVC implementation with persistent storage and state transitions in Aether."
)
struct TodoMVCScreen: View {
  @State private var todoInput = ""
  @AppStorage("todoList") private var todoList: [TodoEntry] = defaultTodos
  @State private var filter = "all"

  var activeTodos: [TodoEntry] {
    todoList.filter { !$0.completed }
  }

  var completedTodos: [TodoEntry] {
    todoList.filter { $0.completed }
  }

  var filteredTodos: [TodoEntry] {
    filter == "active"
      ? activeTodos
      : (filter == "completed" ? completedTodos : todoList)
  }

  var itemsLeftText: String {
    let n = activeTodos.count
    return "\(n) \(n == 1 ? "item" : "items") left"
  }

  func handleAddTodo() {
    let text = todoInput.trimmingCharacters(in: .whitespacesAndNewlines)
    if !text.isEmpty && todoList.count < 24 {
      todoList.append(
        TodoEntry(
          id: "todo_\(Int(Date().timeIntervalSince1970 * 1000))", text: text, completed: false)
      )
      todoInput = ""
    }
  }

  func handleToggleTodo(_ id: String) {
    todoList = todoList.map { t in
      t.id == id ? TodoEntry(id: t.id, text: t.text, completed: !t.completed) : t
    }
  }

  func handleDeleteTodo(_ id: String) {
    todoList = todoList.filter { $0.id != id }
  }

  func handleClearCompleted() {
    todoList = todoList.filter { !$0.completed }
  }

  var body: some View {
    VStack(spacing: 0) {
      TutorialHeader(
        prevPath: "08_rich_third_party_views",
        nextPath: "10_device_integrations"
      )

      VStack(alignment: .leading, spacing: 16) {
        TutorialCard {
          Text("Lesson 9: TodoMVC application")
            .tutorialTitleLarge()
            .accessibilityHeading(.h1)

          Text(
            "Build a stateful TodoMVC application that demonstrates dynamic lists, local state updates, item filters, storage persistence, and badge counts using React Native components and zero-copy StyleSheet extraction."
          )
          .tutorialBodyMedium()
        }

        HStack(spacing: 8) {
          TextField("What needs to be done? (Max 24 tasks)", text: $todoInput)
            .onSubmit {
              handleAddTodo()
            }
            .frame(maxWidth: .infinity)
            .id("todo_main_input")
        }
        .padding(10)
        .frame(maxWidth: .infinity)
        .background(AetherTheme.colors.surface)
        .clipShape(RoundedRectangle(cornerRadius: 12))
        .overlay(
          RoundedRectangle(cornerRadius: 12)
            .stroke(AetherTheme.colors.border, lineWidth: 1)
        )

        ScrollView {
          VStack(alignment: .leading, spacing: 10) {
            ForEach(filteredTodos) { item in
              HStack(spacing: 12) {
                Toggle(
                  "",
                  isOn: Binding(
                    get: { item.completed },
                    set: { _ in handleToggleTodo(item.id) }
                  )
                )
                .toggleStyle(.checkbox)
                .accessibilityLabel("Toggle todo item")
                .id("todo_checkbox")

                VStack(alignment: .leading) {
                  Text(item.text)
                    .font(.system(size: 16))
                    .foregroundStyle(
                      item.completed ? AetherTheme.colors.textMuted : AetherTheme.colors.text
                    )
                    .strikethrough(item.completed)
                    .id("todo_text")
                }
                .frame(maxWidth: .infinity, alignment: .leading)
                .id("todo_text_container")

                VStack {
                  AsyncImage(
                    url: URL(
                      string:
                        "https://fonts.gstatic.com/s/i/short-term/release/googlesymbols/delete/default/24px.svg"
                    )
                  )
                  .frame(width: 20, height: 20)
                  .accessibilityHidden(true)
                }
                .padding(6)
                .clipShape(RoundedRectangle(cornerRadius: 6))
                .onTapGesture {
                  handleDeleteTodo(item.id)
                }
                .accessibilityLabel("Delete todo item")
                .accessibilityAddTraits(.isButton)
                .id("btn_delete_todo")
              }
              .padding(14)
              .frame(maxWidth: .infinity)
              .background(AetherTheme.colors.surface)
              .clipShape(RoundedRectangle(cornerRadius: 8))
              .overlay(
                RoundedRectangle(cornerRadius: 8)
                  .stroke(AetherTheme.colors.border, lineWidth: 1)
              )
              .id("todo_item_box")
            }
          }
          .frame(maxWidth: .infinity)
        }
        .frame(maxHeight: .infinity)

        if !todoList.isEmpty {
          VStack(alignment: .leading, spacing: 2) {
            VStack(alignment: .leading) {
              Text(itemsLeftText)
                .font(.caption.weight(.medium))
                .foregroundStyle(AetherTheme.colors.textMuted)
                .id("lbl_items_left")
            }
            .padding(.bottom, 4)
            .frame(maxWidth: .infinity, alignment: .leading)

            Divider()

            FlowLayout(spacing: 6) {
              FlowLayout(spacing: 6) {
                Button("All") {
                  filter = "all"
                }
                .buttonStyle(filter == "all" ? .primary : .ghost)
                .controlSize(.mini)
                .id("btn_filter_all")

                Button("Active") {
                  filter = "active"
                }
                .buttonStyle(filter == "active" ? .primary : .ghost)
                .controlSize(.mini)
                .id("btn_filter_active")

                Button("Completed") {
                  filter = "completed"
                }
                .buttonStyle(filter == "completed" ? .primary : .ghost)
                .controlSize(.mini)
                .id("btn_filter_completed")
              }

              Spacer()

              Button("Clear completed") {
                handleClearCompleted()
              }
              .buttonStyle(.borderless)
              .controlSize(.mini)
              .disabled(completedTodos.isEmpty)
              .foregroundStyle(AetherTheme.colors.error)
              .id("btn_clear_completed")
            }
            .frame(maxWidth: .infinity)
          }
          .padding(.horizontal, 8)
          .padding(.vertical, 4)
          .frame(maxWidth: .infinity)
          .background(AetherTheme.colors.surface)
          .clipShape(RoundedRectangle(cornerRadius: 12))
          .overlay(
            RoundedRectangle(cornerRadius: 12)
              .stroke(AetherTheme.colors.border, lineWidth: 1)
          )
          .id("todo_footer")
        }
      }
      .padding(16)
      .frame(maxWidth: .infinity, maxHeight: .infinity)
      .tutorialColumn()
    }
    .tutorialScreenContainer()
    .background(AetherTheme.colors.surface)
    .id("root_scope")
  }
}
