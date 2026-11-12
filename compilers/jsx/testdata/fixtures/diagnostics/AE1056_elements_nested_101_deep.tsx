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

// @expect: AE1056
// @outcome: aborted
// 101 JSX elements nested inside one another: one past the wire format's limit of 100 nested messages.
export default function App() {
  return (
    <Box id="b0">
      <Box id="b1">
        <Box id="b2">
          <Box id="b3">
            <Box id="b4">
              <Box id="b5">
                <Box id="b6">
                  <Box id="b7">
                    <Box id="b8">
                      <Box id="b9">
                        <Box id="b10">
                          <Box id="b11">
                            <Box id="b12">
                              <Box id="b13">
                                <Box id="b14">
                                  <Box id="b15">
                                    <Box id="b16">
                                      <Box id="b17">
                                        <Box id="b18">
                                          <Box id="b19">
                                            <Box id="b20">
                                              <Box id="b21">
                                                <Box id="b22">
                                                  <Box id="b23">
                                                    <Box id="b24">
                                                      <Box id="b25">
                                                        <Box id="b26">
                                                          <Box id="b27">
                                                            <Box id="b28">
                                                              <Box id="b29">
                                                                <Box id="b30">
                                                                  <Box id="b31">
                                                                    <Box id="b32">
                                                                      <Box id="b33">
                                                                        <Box id="b34">
                                                                          <Box id="b35">
                                                                            <Box id="b36">
                                                                              <Box id="b37">
                                                                                <Box id="b38">
                                                                                  <Box id="b39">
                                                                                    <Box id="b40">
                                                                                      <Box id="b41">
                                                                                        <Box id="b42">
                                                                                          <Box id="b43">
                                                                                            <Box id="b44">
                                                                                              <Box id="b45">
                                                                                                <Box id="b46">
                                                                                                  <Box id="b47">
                                                                                                    <Box id="b48">
                                                                                                      <Box id="b49">
                                                                                                        <Box id="b50">
                                                                                                          <Box id="b51">
                                                                                                            <Box id="b52">
                                                                                                              <Box id="b53">
                                                                                                                <Box id="b54">
                                                                                                                  <Box id="b55">
                                                                                                                    <Box id="b56">
                                                                                                                      <Box id="b57">
                                                                                                                        <Box id="b58">
                                                                                                                          <Box id="b59">
                                                                                                                            <Box id="b60">
                                                                                                                              <Box id="b61">
                                                                                                                                <Box id="b62">
                                                                                                                                  <Box id="b63">
                                                                                                                                    <Box id="b64">
                                                                                                                                      <Box id="b65">
                                                                                                                                        <Box id="b66">
                                                                                                                                          <Box id="b67">
                                                                                                                                            <Box id="b68">
                                                                                                                                              <Box id="b69">
                                                                                                                                                <Box id="b70">
                                                                                                                                                  <Box id="b71">
                                                                                                                                                    <Box id="b72">
                                                                                                                                                      <Box id="b73">
                                                                                                                                                        <Box id="b74">
                                                                                                                                                          <Box id="b75">
                                                                                                                                                            <Box id="b76">
                                                                                                                                                              <Box id="b77">
                                                                                                                                                                <Box id="b78">
                                                                                                                                                                  <Box id="b79">
                                                                                                                                                                    <Box id="b80">
                                                                                                                                                                      <Box id="b81">
                                                                                                                                                                        <Box id="b82">
                                                                                                                                                                          <Box id="b83">
                                                                                                                                                                            <Box id="b84">
                                                                                                                                                                              <Box id="b85">
                                                                                                                                                                                <Box id="b86">
                                                                                                                                                                                  <Box id="b87">
                                                                                                                                                                                    <Box id="b88">
                                                                                                                                                                                      <Box id="b89">
                                                                                                                                                                                        <Box id="b90">
                                                                                                                                                                                          <Box id="b91">
                                                                                                                                                                                            <Box id="b92">
                                                                                                                                                                                              <Box id="b93">
                                                                                                                                                                                                <Box id="b94">
                                                                                                                                                                                                  <Box id="b95">
                                                                                                                                                                                                    <Box id="b96">
                                                                                                                                                                                                      <Box id="b97">
                                                                                                                                                                                                        <Box id="b98">
                                                                                                                                                                                                          <Box id="b99">
                                                                                                                                                                                                            <Box id="b100"></Box>
                                                                                                                                                                                                          </Box>
                                                                                                                                                                                                        </Box>
                                                                                                                                                                                                      </Box>
                                                                                                                                                                                                    </Box>
                                                                                                                                                                                                  </Box>
                                                                                                                                                                                                </Box>
                                                                                                                                                                                              </Box>
                                                                                                                                                                                            </Box>
                                                                                                                                                                                          </Box>
                                                                                                                                                                                        </Box>
                                                                                                                                                                                      </Box>
                                                                                                                                                                                    </Box>
                                                                                                                                                                                  </Box>
                                                                                                                                                                                </Box>
                                                                                                                                                                              </Box>
                                                                                                                                                                            </Box>
                                                                                                                                                                          </Box>
                                                                                                                                                                        </Box>
                                                                                                                                                                      </Box>
                                                                                                                                                                    </Box>
                                                                                                                                                                  </Box>
                                                                                                                                                                </Box>
                                                                                                                                                              </Box>
                                                                                                                                                            </Box>
                                                                                                                                                          </Box>
                                                                                                                                                        </Box>
                                                                                                                                                      </Box>
                                                                                                                                                    </Box>
                                                                                                                                                  </Box>
                                                                                                                                                </Box>
                                                                                                                                              </Box>
                                                                                                                                            </Box>
                                                                                                                                          </Box>
                                                                                                                                        </Box>
                                                                                                                                      </Box>
                                                                                                                                    </Box>
                                                                                                                                  </Box>
                                                                                                                                </Box>
                                                                                                                              </Box>
                                                                                                                            </Box>
                                                                                                                          </Box>
                                                                                                                        </Box>
                                                                                                                      </Box>
                                                                                                                    </Box>
                                                                                                                  </Box>
                                                                                                                </Box>
                                                                                                              </Box>
                                                                                                            </Box>
                                                                                                          </Box>
                                                                                                        </Box>
                                                                                                      </Box>
                                                                                                    </Box>
                                                                                                  </Box>
                                                                                                </Box>
                                                                                              </Box>
                                                                                            </Box>
                                                                                          </Box>
                                                                                        </Box>
                                                                                      </Box>
                                                                                    </Box>
                                                                                  </Box>
                                                                                </Box>
                                                                              </Box>
                                                                            </Box>
                                                                          </Box>
                                                                        </Box>
                                                                      </Box>
                                                                    </Box>
                                                                  </Box>
                                                                </Box>
                                                              </Box>
                                                            </Box>
                                                          </Box>
                                                        </Box>
                                                      </Box>
                                                    </Box>
                                                  </Box>
                                                </Box>
                                              </Box>
                                            </Box>
                                          </Box>
                                        </Box>
                                      </Box>
                                    </Box>
                                  </Box>
                                </Box>
                              </Box>
                            </Box>
                          </Box>
                        </Box>
                      </Box>
                    </Box>
                  </Box>
                </Box>
              </Box>
            </Box>
          </Box>
        </Box>
      </Box>
    </Box>
  );
}
