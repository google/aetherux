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

import {
  StyleSheet,
  Text,
  TextInput,
  TouchableOpacity,
  View,
} from 'react-native';
import TutorialHeader from './TutorialHeader';

export const metadata = {
  title: 'Lesson 9: TodoMVC application',
  description:
    'Full-featured TodoMVC implementation with persistent storage and state transitions in Aether.',
};

const styles = StyleSheet.create({
  card: {
    padding: 16,
    backgroundColor: 'var(--color-surface)',
    borderWidth: 1,
    borderColor: 'var(--color-border)',
    borderRadius: 12,
  },
  inputCard: {
    backgroundColor: 'var(--color-surface)',
    borderRadius: 12,
    padding: 10,
    borderWidth: 1,
    borderColor: 'var(--color-border)',
    width: '100%',
  },
  todoInput: {
    flex: 1,
  },
  todoItem: {
    backgroundColor: 'var(--color-surface)',
    padding: 14,
    borderRadius: 8,
    borderWidth: 1,
    borderColor: 'var(--color-border)',
    width: '100%',
  },
  todoText: {
    fontSize: 16,
    color: 'var(--color-text)',
  },
  todoTextCompleted: {
    fontSize: 16,
    color: 'var(--color-text-muted)',
    textDecorationLine: 'line-through',
  },
  deleteBtn: {
    padding: 6,
    borderRadius: 6,
  },
  footerCard: {
    backgroundColor: 'var(--color-surface)',
    borderRadius: 12,
    paddingHorizontal: 8,
    paddingVertical: 4,
    borderWidth: 1,
    borderColor: 'var(--color-border)',
    width: '100%',
  },
  itemsLeftLabel: {
    fontSize: 12,
    color: 'var(--color-text-muted)',
    fontWeight: '500',
  },
});

interface TodoItem {
  id: string;
  text: string;
  completed: boolean;
}

const DEFAULT_TODOS: TodoItem[] = [
  {
    id: 'todo_1',
    text: 'Learn Aether fundamentals',
    completed: false,
  },
  {
    id: 'todo_2',
    text: 'Deploy dev server on Cloudtop',
    completed: true,
  },
  {
    id: 'todo_3',
    text: 'Verify hot reload sync',
    completed: false,
  },
];

export default function TodoMVCCard(props: any) {
  const [todoInput, setTodoInput] = useState('');
  const [todoList, setTodoList] = useStorage(DEFAULT_TODOS);
  const [filter, setFilter] = useState<'all' | 'active' | 'completed'>('all');

  const todos: TodoItem[] = todoList;

  const activeTodos = todos.filter((t: TodoItem) => !t.completed);
  const completedTodos = todos.filter((t: TodoItem) => t.completed);
  const filteredTodos =
    filter === 'active'
      ? activeTodos
      : filter === 'completed'
        ? completedTodos
        : todos;

  const activeCount = activeTodos.length;
  const itemsLeftText = `${activeCount} ${activeCount === 1 ? 'item' : 'items'} left`;

  const handleAddTodo = () => {
    const text = todoInput.trim();
    if (text.length > 0 && todos.length < 24) {
      setTodoList([
        ...todos,
        {id: `todo_${Date.now()}`, text, completed: false},
      ]);
      setTodoInput('');
    }
  };

  const handleToggleTodo = (id: string) => {
    setTodoList(
      todos.map((t: TodoItem) =>
        t.id === id ? {...t, completed: !t.completed} : t,
      ),
    );
  };

  const handleDeleteTodo = (id: string) => {
    setTodoList(todos.filter((t: TodoItem) => t.id !== id));
  };

  const handleClearCompleted = () => {
    setTodoList(todos.filter((t: TodoItem) => !t.completed));
  };

  return (
    <main>
      <VStack
        id="root_scope"
        className="tutorial-screen-container"
        style={{
          gap: 0,
          padding: 0,
          backgroundColor: 'var(--color-surface)',
          width: '100%',
          height: '100%',
        }}>
        {/* Dynamic Navigation Header for Onboarding Portal */}
        <TutorialHeader
          prevPath="08_rich_third_party_views"
          nextPath="10_device_integrations"
        />

        <VStack className="tutorial-column"
          style={{
            padding: 16,
            gap: 16,
            width: '100%',
            flexGrow: 1,
            height: '100%',
          }}>
          {/* Lesson Intro Card */}
          <View style={styles.card}>
            <VStack style={{gap: 8}}>
              <h1 className="tutorial-title-large">
                Lesson 9: TodoMVC application
              </h1>
              <p className="tutorial-body-medium">
                Build a stateful TodoMVC application that demonstrates dynamic
                lists, local state updates, item filters, storage persistence,
                and badge counts using React Native components and zero-copy
                StyleSheet extraction.
              </p>
            </VStack>
          </View>

          <View style={styles.inputCard}>
            <HStack
              style={{
                gap: 8,
                alignItems: 'center',
                width: '100%',
              }}>
              <TextInput
                id="todo_main_input"
                placeholder="What needs to be done? (Max 24 tasks)"
                value={todoInput}
                onChangeText={setTodoInput}
                onKeyDown={(e: any) => {
                  if (e.key === 'Enter') {
                    handleAddTodo();
                  }
                }}
                style={styles.todoInput}
              />
            </HStack>
          </View>

          <ScrollView
            style={{flexDirection: 'column', flexGrow: 1, width: '100%'}}>
            <VStack style={{gap: 10, width: '100%'}}>
              {filteredTodos.map((item) => (
                <View
                  key={item.id}
                  id="todo_item_box"
                  style={styles.todoItem}
                  className="todo-row">
                  <HStack
                    style={{
                      gap: 12,
                      alignItems: 'center',
                      width: '100%',
                    }}>
                    <input
                      type="checkbox"
                      id="todo_checkbox"
                      aria-label="Toggle todo item"
                      checked={item.completed}
                      onChange={() => handleToggleTodo(item.id)}
                    />

                    <div id="todo_text_container" style={{flexGrow: 1}}>
                      <Text
                        id="todo_text"
                        style={
                          item.completed
                            ? styles.todoTextCompleted
                            : styles.todoText
                        }>
                        {item.text}
                      </Text>
                    </div>

                    <TouchableOpacity
                      id="btn_delete_todo"
                      style={styles.deleteBtn}
                      className="trash-btn clickable"
                      onPress={() => handleDeleteTodo(item.id)}
                      role="button"
                      aria-label="Delete todo item">
                      <img
                        style={{width: '20px', height: '20px'}}
                        src="https://fonts.gstatic.com/s/i/short-term/release/googlesymbols/delete/default/24px.svg"
                        alt=""
                        aria-hidden={true}
                      />
                    </TouchableOpacity>
                  </HStack>
                </View>
              ))}
            </VStack>
          </ScrollView>

          {todos.length > 0 && (
            <View id="todo_footer" style={styles.footerCard}>
              <VStack style={{gap: 2, width: '100%'}}>
                {/* Row 1: Item Count */}
                <div
                  style={{
                    width: '100%',
                    padding: '0 0 4px 0',
                    borderBottom: '1px solid var(--color-border)',
                  }}>
                  <Text id="lbl_items_left" style={styles.itemsLeftLabel}>
                    {itemsLeftText}
                  </Text>
                </div>

                {/* Row 2: Filter Buttons and Clear completed */}
                <HStack
                  style={{
                    alignItems: 'center',
                    flexWrap: 'wrap',
                    gap: 6,
                    padding: 0,
                    width: '100%',
                  }}>
                  <HStack style={{gap: 6, flexWrap: 'wrap'}}>
                    <Button
                      id="btn_filter_all"
                      variant={filter === 'all' ? 'primary' : 'ghost'}
                      size="xs"
                      onClick={() => setFilter('all')}>
                      All
                    </Button>

                    <Button
                      id="btn_filter_active"
                      variant={filter === 'active' ? 'primary' : 'ghost'}
                      size="xs"
                      onClick={() => setFilter('active')}>
                      Active
                    </Button>

                    <Button
                      id="btn_filter_completed"
                      variant={filter === 'completed' ? 'primary' : 'ghost'}
                      size="xs"
                      onClick={() => setFilter('completed')}>
                      Completed
                    </Button>
                  </HStack>

                  <div style={{flexGrow: 1}} />

                  <Button
                    id="btn_clear_completed"
                    variant="ghost"
                    size="xs"
                    disabled={completedTodos.length === 0}
                    style={{color: 'var(--color-error)'}}
                    onClick={handleClearCompleted}>
                    Clear completed
                  </Button>
                </HStack>
              </VStack>
            </View>
          )}
        </VStack>
      </VStack>
    </main>
  );
}
