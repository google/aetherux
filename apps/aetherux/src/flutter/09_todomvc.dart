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

import 'package:aether_flutter/aether_annotations.dart';
import 'package:flutter/material.dart';
import 'package:flutter_svg/flutter_svg.dart';

import 'global.dart';
import 'tutorial_header.dart';

const List<Map<String, dynamic>> _defaultTodos = [
  {'id': 'todo_1', 'text': 'Learn Aether fundamentals', 'completed': false},
  {'id': 'todo_2', 'text': 'Deploy dev server on Cloudtop', 'completed': true},
  {'id': 'todo_3', 'text': 'Verify hot reload sync', 'completed': false},
];

@Screen(
  title: 'Lesson 9: TodoMVC application',
  description: 'Full-featured TodoMVC implementation with persistent storage and state transitions in Aether.',
)
class TodoMVCCardScreen extends StatefulWidget {
  const TodoMVCCardScreen({super.key});

  @override
  State<TodoMVCCardScreen> createState() => _TodoMVCCardScreenState();
}

class _TodoMVCCardScreenState extends State<TodoMVCCardScreen> {
  final todoInput = TextEditingController();

  @Persisted()
  List<Map<String, dynamic>> todoList = _defaultTodos;

  String filter = 'all';

  void handleAddTodo() {
    final text = todoInput.text.trim();
    if (text.isNotEmpty && todoList.length < 24) {
      setState(() {
        todoList = [
          ...todoList,
          {
            'id': 'todo_${todoList.length + 1}',
            'text': text,
            'completed': false,
          },
        ];
        todoInput.clear();
      });
    }
  }

  @override
  void dispose() {
    todoInput.dispose();
    super.dispose();
  }

  void handleToggleTodo(String id) {
    setState(() {
      todoList = todoList
          .map(
            (t) => t['id'] == id
                ? {...t, 'completed': !(t['completed'] as bool)}
                : t,
          )
          .toList();
    });
  }

  void handleDeleteTodo(String id) {
    setState(() {
      todoList = todoList.where((t) => t['id'] != id).toList();
    });
  }

  void handleClearCompleted() {
    setState(() {
      todoList = todoList.where((t) => !(t['completed'] as bool)).toList();
    });
  }

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final activeTodos = todoList
        .where((t) => !(t['completed'] as bool))
        .toList();
    final completedTodos = todoList
        .where((t) => t['completed'] as bool)
        .toList();
    final filteredTodos = filter == 'active'
        ? activeTodos
        : filter == 'completed'
        ? completedTodos
        : todoList;
    final activeCount = activeTodos.length;
    final itemsLeftText =
        '$activeCount ${activeCount == 1 ? 'item' : 'items'} left';

    return Scaffold(
      backgroundColor: theme.colorScheme.surfaceContainerLow,
      body: Column(
        key: const ValueKey('root_scope'),
        children: [
          const TutorialHeader(
            prevPath: '08_rich_third_party_views',
            nextPath: '10_device_integrations',
          ),
          Expanded(
            child: Center(
              child: Container(
                width: double.infinity,
                height: double.infinity,
                constraints: const BoxConstraints(maxWidth: 760),
                padding: kScreenPadding,
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  spacing: 16,
                  children: [
                    TutorialCard(
                      child: Column(
                        crossAxisAlignment: CrossAxisAlignment.start,
                        spacing: 8,
                        children: [
                          Text(
                            'Lesson 9: TodoMVC application',
                            style: theme.textTheme.headlineSmall,
                          ),
                          Text(
                            'Build a stateful TodoMVC application that demonstrates dynamic lists, local state updates, item filters, storage persistence, and badge counts using React Native components and zero-copy StyleSheet extraction.',
                            style: theme.textTheme.bodyMedium,
                          ),
                        ],
                      ),
                    ),
                    Container(
                      width: double.infinity,
                      padding: const EdgeInsets.all(10),
                      decoration: BoxDecoration(
                        color: theme.colorScheme.surface,
                        borderRadius: kCardBorderRadius,
                        border: Border.all(
                          color: theme.colorScheme.outlineVariant,
                        ),
                      ),
                      child: Row(
                        spacing: 8,
                        children: [
                          Expanded(
                            child: TextField(
                              key: const ValueKey('todo_main_input'),
                              controller: todoInput,
                              decoration: const InputDecoration(
                                hintText:
                                    'What needs to be done? (Max 24 tasks)',
                              ),
                              onSubmitted: (_) => handleAddTodo(),
                            ),
                          ),
                        ],
                      ),
                    ),
                    Expanded(
                      child: SingleChildScrollView(
                        child: Column(
                          spacing: 10,
                          children: [
                            for (final item in filteredTodos)
                              Container(
                                key: ValueKey(item['id']),
                                padding: const EdgeInsets.all(14),
                                decoration: BoxDecoration(
                                  color: theme.colorScheme.surface,
                                  borderRadius: kSubtleBorderRadius,
                                  border: Border.all(
                                    color: theme.colorScheme.outlineVariant,
                                  ),
                                ),
                                child: Row(
                                  key: const ValueKey('todo_item_box'),
                                  spacing: 12,
                                  children: [
                                    Semantics(
                                      label: 'Toggle todo item',
                                      child: Checkbox(
                                        key: const ValueKey('todo_checkbox'),
                                        value: item['completed'] as bool,
                                        onChanged: (_) => handleToggleTodo(
                                          item['id'] as String,
                                        ),
                                      ),
                                    ),
                                    Expanded(
                                      child: Text(
                                        item['text'] as String,
                                        key: const ValueKey('todo_text'),
                                        style: TextStyle(
                                          fontSize: 16,
                                          color: (item['completed'] as bool)
                                              ? theme
                                                    .colorScheme
                                                    .onSurfaceVariant
                                              : theme.colorScheme.onSurface,
                                          decoration:
                                              (item['completed'] as bool)
                                              ? TextDecoration.lineThrough
                                              : TextDecoration.none,
                                        ),
                                      ),
                                    ),
                                    Semantics(
                                      label: 'Delete todo item',
                                      button: true,
                                      child: GestureDetector(
                                        key: const ValueKey('btn_delete_todo'),
                                        onTap: () => handleDeleteTodo(
                                          item['id'] as String,
                                        ),
                                        child: Padding(
                                          padding: const EdgeInsets.all(6),
                                          child: Semantics(
                                            excludeSemantics: true,
                                            child: SvgPicture.network(
                                              'https://fonts.gstatic.com/s/i/short-term/release/googlesymbols/delete/default/24px.svg',
                                              width: 20,
                                              height: 20,
                                              semanticsLabel: '',
                                            ),
                                          ),
                                        ),
                                      ),
                                    ),
                                  ],
                                ),
                              ),
                          ],
                        ),
                      ),
                    ),
                    if (todoList.isNotEmpty)
                      Container(
                        key: const ValueKey('todo_footer'),
                        width: double.infinity,
                        padding: const EdgeInsets.symmetric(
                          horizontal: 8,
                          vertical: 4,
                        ),
                        decoration: BoxDecoration(
                          color: theme.colorScheme.surface,
                          borderRadius: kCardBorderRadius,
                          border: Border.all(
                            color: theme.colorScheme.outlineVariant,
                          ),
                        ),
                        child: Column(
                          crossAxisAlignment: CrossAxisAlignment.start,
                          spacing: 2,
                          children: [
                            Container(
                              width: double.infinity,
                              padding: const EdgeInsets.only(bottom: 4),
                              decoration: BoxDecoration(
                                border: Border(
                                  bottom: BorderSide(
                                    color: theme.colorScheme.outlineVariant,
                                  ),
                                ),
                              ),
                              child: Text(
                                itemsLeftText,
                                key: const ValueKey('lbl_items_left'),
                                style: theme.textTheme.labelSmall?.copyWith(
                                  fontWeight: FontWeight.w500,
                                  color: theme.colorScheme.onSurfaceVariant,
                                ),
                              ),
                            ),
                            Row(
                              spacing: 6,
                              children: [
                                Wrap(
                                  spacing: 6,
                                  children: [
                                    ChoiceChip(
                                      key: const ValueKey('btn_filter_all'),
                                      label: const Text('All'),
                                      selected: filter == 'all',
                                      side: BorderSide.none,
                                      visualDensity: VisualDensity.compact,
                                      onSelected: (_) =>
                                          setState(() => filter = 'all'),
                                    ),
                                    ChoiceChip(
                                      key: const ValueKey('btn_filter_active'),
                                      label: const Text('Active'),
                                      selected: filter == 'active',
                                      side: BorderSide.none,
                                      visualDensity: VisualDensity.compact,
                                      onSelected: (_) =>
                                          setState(() => filter = 'active'),
                                    ),
                                    ChoiceChip(
                                      key: const ValueKey(
                                        'btn_filter_completed',
                                      ),
                                      label: const Text('Completed'),
                                      selected: filter == 'completed',
                                      side: BorderSide.none,
                                      visualDensity: VisualDensity.compact,
                                      onSelected: (_) =>
                                          setState(() => filter = 'completed'),
                                    ),
                                  ],
                                ),
                                const Spacer(),
                                TextButton(
                                  key: const ValueKey('btn_clear_completed'),
                                  style: TextButton.styleFrom(
                                    visualDensity: const VisualDensity(
                                      horizontal: VisualDensity.minimumDensity,
                                      vertical: VisualDensity.minimumDensity,
                                    ),
                                  ),
                                  onPressed: completedTodos.isEmpty
                                      ? null
                                      : handleClearCompleted,
                                  child: Text(
                                    'Clear completed',
                                    style: TextStyle(
                                      color: theme.colorScheme.error,
                                    ),
                                  ),
                                ),
                              ],
                            ),
                          ],
                        ),
                      ),
                  ],
                ),
              ),
            ),
          ),
        ],
      ),
    );
  }
}
