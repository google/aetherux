---
# Copyright 2026 Google LLC
#
# Licensed under the Apache License, Version 2.0 (the "License");
# you may not use this file except in compliance with the License.
# You may obtain a copy of the License at
#
#     http://www.apache.org/licenses/LICENSE-2.0
#
# Unless required by applicable law or agreed to in writing, software
# distributed under the License is distributed on an "AS IS" BASIS,
# WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
# See the License for the specific language governing permissions and
# limitations under the License.
title: "Estado, almacenamiento y formularios"
sidebar_title: "Estado, almacenamiento y formularios"
description: "Cinco ámbitos de estado (props, state, session, storage, sys), hooks de estado y entidades entre dialectos, reversión optimista y parches state_delta del servidor."
layout: "default"
---

Aether evalúa las vinculaciones reactivas localmente en Rust mediante
árboles de sintaxis abstracta (AST) de Common Expression Language (CEL) y
comandos de estado declarativos; no se necesita una máquina virtual de
JavaScript para el estado estándar, las expresiones derivadas ni las
actualizaciones optimistas de entidades.

## Cinco ámbitos de estado

| Ámbito | Duración y almacén de respaldo | Reglas de acceso y confianza |
| :--- | :--- | :--- |
| **`props`** | Props de solo lectura del componente principal o datos del servidor en tiempo de solicitud (`props.user`). | Disponible en todo el árbol de componentes. |
| **`state`** | Estado mutable local de la pantalla (`state.<key>`); se restablece cuando la ruta se desmonta. | Las rutas no confiables se limitan a claves `sandbox.*`. |
| **`session`** | Estado del proceso en memoria (`session.<key>`, `sessionStorage` en la web) que se conserva entre navegaciones de ruta. | Solo rutas confiables. |
| **`storage`** | Almacenamiento duradero en el dispositivo (`storage.<key>`, SQLite en móviles, `localStorage` en la web). | Solo rutas confiables. |
| **`sys`** | Señales de solo lectura del dispositivo y del área visible (`sys.theme`, `sys.screenWidth`, `sys.locale`). | Legible en todas las rutas. |

Inicializa datos sin conexión o de vista previa colocando un archivo
complementario `<route>.mock.json` junto al archivo de tu ruta, o importa
un archivo `.json` estático (`import data from "./d.json"` inicializa
`state.data` en tiempo de compilación; un JSON faltante o mal formado
falla con `AE1063`).

## Primitivas de estado y recursos entre dialectos

| Propósito | Compose (`.kt`) | SwiftUI (`.swift`) | JSX (`.tsx`) | Flutter (`.dart`) |
| :--- | :--- | :--- | :--- | :--- |
| **Estado de pantalla** | `remember { mutableStateOf(...) }` | `@State` | `useState(init)` | Campos `State<T>` + `setState` |
| **Estado de sesión** | `rememberSessionState(key, init)` | `@SceneStorage(key)` | `useSession(init)` / `useSession(key, init)` | `@SessionState` |
| **Almacenamiento persistente** | `rememberStorageState(key, init)` | `@AppStorage(key)` | `useStorage(init)` / `useStorage(key, init)` | `@PersistentState` |
| **Consulta HTTP en caché** | `rememberQuery(id, url)` | `@AetherQuery(id, url:)` | `useQuery(id, url, opts?)` | `@QueryResource` |
| **Entidad normalizada** | `rememberEntity(type, id)` | `@AetherEntity(type, id:)` | `useEntity(type, id)` | `@EntityResource` |
| **Colección de entidades** | `rememberEntitySet(id, opts)` | `@AetherEntitySet(id, ...)` | `useEntitySet(id, opts)` | `@EntitySetResource` |
| **Formulario y contexto** | `serverAction(...)`, parámetros léxicos | `Aether.dispatchAction(...)` | `useActionState`, `useOptimistic`, `useContext` | `http.post` + `setState` |

Restricciones del compilador sobre las declaraciones de estado:

*   **Inicializadores literales (`AE1059`, `AE1069`)**: Los valores iniciales
    del estado deben ser literales en tiempo de compilación (`AE1059`). Una
    cadena que parece JSON, como el `useState('{"kind": "plan2d"}')` de un
    editor de código, empieza siendo una cadena en todos los clientes; pasa un
    literal real de arreglo u objeto (`useState([1, 2])`) cuando quieras una
    colección. `AE1069` rechaza el texto JSON solo donde un cliente vuelve a
    leer el valor desde texto sin tipo: valores iniciales de `useStorage`,
    valores predeterminados de experimentos y el estado de un componente
    renderizado bajo una condición.
*   **Sin estado local dentro de filas repetidas (`AE1090`)**: Los
    componentes renderizados dentro de `.map(...)` o `renderItem` se
    insertan en una única plantilla repetidora compartida (`Each`).
    Declarar `useState` dentro de un componente secundario repetido
    comparte una sola ranura de estado entre todas las filas (`AE1090`);
    almacena el estado por elemento en el registro de la lista, en un mapa
    indexado por ID de elemento o mediante `useEntity`.
*   **Alcance de estado en hooks personalizados y componentes (`AE1111`, `AE1112`)**:
    Aether expande los hooks personalizados (`use*`) y componentes secundarios
    de forma estática en tiempo de compilación. `useState` declarado dentro de
    un hook personalizado o componente secundario recibe un prefijo por punto
    de llamada (`<Name>_N__<var>`) para aislar cada instancia; usa los valores
    y setters devueltos por el hook en lugar de `Aether.read("var")` /
    `Aether.write("var", ...)` (`AE1112`). `useStorage` y `useSession` siempre
    permanecen globales (`storage.<key>`, `session.<key>`) sin prefijo de
    instancia; pasa una clave plana explícita (`useStorage("density", "cozy")`,
    validada por `AE1111`) para compartir o parametrizar claves persistentes.
    Los manejadores JS de hooks personalizados se elevan una sola vez por
    instancia al módulo de script de la ruta.
*   **Sentencias de nivel superior (`AE1113`, `AE1114`)**: las sentencias al
    inicio de la ruta o de un módulo que importa (`Object.assign(registry,
    {...})`, `init()`, un bucle) se ejecutan una vez al cargar los scripts de la
    pantalla, en el orden en que JavaScript evalúa los módulos. Si una lanza un
    error, se informa en la consola y la pantalla sigue funcionando. La que
    necesita algo sin valor en ejecución (JSX, un componente, la importación de
    un paquete, `import.meta`, un `await` de nivel superior) se omite con
    `AE1113`. `AE1114` avisa cuando un hook oculta una importación del mismo
    nombre que nada más usa.
*   **Vinculaciones tipadas (`AE1042`–`AE1044`, `AE1058`)**: Las listas de
    opciones de selección múltiple deben vincularse a un estado de arreglo
    en lugar de cadenas escalares (`AE1042`, `AE1043`). Las expresiones de
    vinculación o los filtros de lista no admitidos emiten `AE1058` o
    `AE1044`.

## Entidades normalizadas y reversión optimista

`useQuery` y `useEntitySet` requieren un `fetchUrl` explícito (`AE1083`),
y `useEntitySet` requiere una cadena `entityType` sin `:` (`AE1082`).
Dado que todas las rutas comparten una única entrada de caché en toda la
app por `id` de recurso, si dos rutas declaran el mismo `id` con distintas
opciones de caché o de obtención, la compilación falla (`AE1089`).

Combina `rollbackId` en `updateEntity` (o `removeEntity`) con
`rollbackOnError: true` en `Aether.serverAction` (`serverAction` en
Compose, `Aether.dispatchAction` en SwiftUI) para revertir automáticamente
las mutaciones fallidas:

```tsx
export default function PostCard({ postId }: { postId: string }) {
  const [post, updatePost] = useEntity("post", postId);

  const handleLike = () => {
    updatePost(
      (prev) => ({ likes: (prev?.likes || 0) + 1 }),
      { rollbackId: "rb_like" }
    );
    Aether.serverAction(
      "/api/posts/like",
      { id: postId },
      { rollbackOnError: true, rollbackId: "rb_like" }
    );
  };

  return <Button onClick={handleLike}>Likes: {post?.likes || 0}</Button>;
}
```

Si llega una actualización en segundo plano o un delta del servidor
mientras una edición optimista está en curso, Aether reajusta la base con
los campos recientes del servidor debajo de los valores optimistas
pendientes para que una reversión posterior restaure la instantánea más
reciente del servidor.

## Respuestas incrementales `state_delta`

Los endpoints de acción (`POST` JSON o gRPC `SubmitAction`) pueden aplicar
parches al estado y a las entidades normalizadas en el lugar sin
retransmitir el árbol de diseño, conservando la posición de
desplazamiento, el foco de entrada y las animaciones activas:

```json
{
  "state_delta": [
    { "op": "replace", "path": "/likes", "value": 43 },
    { "op": "add", "path": "/comments", "value": { "id": "c1", "text": "Nice!" } }
  ],
  "result": { "status": "ok" },
  "entities": {
    "comment:c1": { "id": "c1", "text": "Nice!" }
  }
}
```

| `op` del parche | Destino | Comportamiento del cliente |
| :--- | :--- | :--- |
| **`replace`** | Clave escalar, de mapa o de lista | Actualiza la clave y vuelve a evaluar solo las vinculaciones dependientes. |
| **`add`** | Clave de lista | Agrega elementos al final (crea la lista si no está definida) y monta solo las filas repetidas nuevas. |
| **`remove`** (con `value`) | Clave de lista | Elimina los elementos con igualdad profunda respecto a `value` y conserva las instancias de las filas restantes. |
| **`remove`** (sin `value`) | Cualquier clave de estado | Elimina la clave del almacén de estado. |

## Claves integradas del entorno `sys`

| Clave | Tipo | Descripción |
| :--- | :--- | :--- |
| `sys.platform` | `"android" \| "ios" \| "web" \| "flutter"` | Identificador de la plataforma host. |
| `sys.screenWidth`, `sys.screenHeight` | `number` | Dimensiones del área visible en píxeles independientes de la densidad (`dp` o `px` de CSS). |
| `sys.theme` | `"light" \| "dark"` | Esquema de color activo del sistema o de la app. |
| `sys.contrast` | `"normal" \| "more"` | Preferencia activa de accesibilidad de alto contraste. |
| `sys.locale`, `sys.deviceLocale` | `string` | Configuración regional negociada de la app (mensajes) y configuración regional del dispositivo (formato de números y fechas). |
| `sys.dir` | `"ltr" \| "rtl"` | Dirección activa del diseño. |
| `sys.network` | `"wifi" \| "cellular" \| "offline"` | Estado de conectividad del dispositivo (`sys.offline.pending` y `sys.offline.rejected` registran las ediciones sin conexión en cola). |
| `sys.experiments` | `Record<string, unknown>` | Marcas de experimentos activas y asignaciones de variantes. Consulta [Ejecutar experimentos](experimentation). |

## Siguientes pasos

*   Configura transiciones de ruta, caché SWR y colas sin conexión en
    [Rutas, caché y precarga](navigation).
*   Comparte estado entre una app host nativa y `AetherHost` en
    [Integrar IU generada por IA](quickstart).
*   Procesa acciones del servidor en el backend en
    [Configurar el servidor](server).
