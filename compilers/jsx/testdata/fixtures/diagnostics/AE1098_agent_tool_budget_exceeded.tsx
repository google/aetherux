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

// @expect: AE1098
// @outcome: ok
// A tool name over the 30 characters Chrome recommends for WebMCP: agents see
// a hashed wire name, and the arguments map back to the name written here.
export default function Search() {
  const [query, setQuery] = useState('');
  useTool('search_available_flights_for_the_selected_route', {
    description: 'Search available flights for the selected route',
    parameters: {query: {type: 'string', description: 'Free-text query'}},
    execute: (args) => {
      setQuery(args.query);
    },
  });
  return <Text id="query">{query}</Text>;
}
