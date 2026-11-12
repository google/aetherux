/*
 * Copyright 2026 Google LLC
 *
 * Licensed under the Apache License, Version 2.0 (the "License");
 * you may not use this file except in compliance with the License.
 * You may obtain a copy of the License at
 *
 *     http://www.apache.org/licenses/LICENSE-2.0
 *
 * Unless required by applicable law or agreed to in writing, software
 * distributed under the License is distributed on an "AS IS" BASIS,
 * WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
 * See the License for the specific language governing permissions and
 * limitations under the License.
 */

#ifndef AETHER_HPP_
#define AETHER_HPP_

#include "aether/aether.h"
#include <cstring>
#include <functional>
#include <memory>
#include <string>
#include <string_view>
#include <utility>
#include <vector>

#if defined(ABSL_NAMESPACE_BEGIN)
  #ifndef AETHER_HAS_ABSEIL
    #define AETHER_HAS_ABSEIL 1
  #endif
#elif defined(__has_include)
  #if __has_include(<absl/status/status.h>) && __has_include(<absl/status/statusor.h>)
    #include "absl/status/status.h"
    #include "absl/status/statusor.h"
    #define AETHER_HAS_ABSEIL 1
  #endif
#endif

namespace aether {

#if AETHER_HAS_ABSEIL
inline absl::Status ToAbslStatus(const AetherStatus& c_status) {
  if (c_status.code == AETHER_OK) {
    return absl::OkStatus();
  }
  return absl::Status(static_cast<absl::StatusCode>(c_status.code),
                      std::string_view(c_status.message, c_status.message_len));
}

inline absl::Status ConsumeAbslStatus(AetherStatus* c_status) {
  if (c_status == nullptr || c_status->code == AETHER_OK) {
    return absl::OkStatus();
  }
  absl::Status status(
      static_cast<absl::StatusCode>(c_status->code),
      std::string_view(c_status->message, c_status->message_len));
  aether_status_free(c_status);
  return status;
}

template <typename T>
inline absl::StatusOr<T> MakeStatusOr(const AetherStatus& status, T value) {
  if (status.code == AETHER_OK) {
    return std::move(value);
  }
  return ToAbslStatus(status);
}
#endif

class ScopedBuffer {
 public:
  explicit ScopedBuffer(AetherBuffer buffer) : buffer_(buffer) {}
  ~ScopedBuffer() { aether_buffer_release(&buffer_); }

  ScopedBuffer(const ScopedBuffer&) = delete;
  ScopedBuffer& operator=(const ScopedBuffer&) = delete;

  ScopedBuffer(ScopedBuffer&& other) noexcept : buffer_(other.buffer_) {
    other.buffer_ = {nullptr, 0, nullptr, nullptr};
  }

  ScopedBuffer& operator=(ScopedBuffer&& other) noexcept {
    if (this != &other) {
      aether_buffer_release(&buffer_);
      buffer_ = other.buffer_;
      other.buffer_ = {nullptr, 0, nullptr, nullptr};
    }
    return *this;
  }

  const uint8_t* data() const { return buffer_.data; }
  size_t size() const { return buffer_.size; }
  std::string_view as_string_view() const {
    return std::string_view(reinterpret_cast<const char*>(buffer_.data), buffer_.size);
  }

 private:
  AetherBuffer buffer_;
};

struct ActiveStudy {
  std::string study_id;
  std::string arm;
  std::vector<std::pair<std::string, std::string>> flags;
};

class HostResolver {
 public:
  HostResolver() : handle_(aether_host_resolver_new()) {}
  ~HostResolver() {
    if (handle_ != nullptr) {
      aether_host_resolver_free(handle_);
    }
  }

  HostResolver(const HostResolver&) = delete;
  HostResolver& operator=(const HostResolver&) = delete;

  HostResolver(HostResolver&& other) noexcept : handle_(other.handle_) {
    other.handle_ = nullptr;
  }

  HostResolver& operator=(HostResolver&& other) noexcept {
    if (this != &other) {
      if (handle_ != nullptr) {
        aether_host_resolver_free(handle_);
      }
      handle_ = other.handle_;
      other.handle_ = nullptr;
    }
    return *this;
  }

  void ClearCache() {
    if (handle_ != nullptr) {
      aether_host_resolver_clear_cache(handle_);
    }
  }

  bool RegisterBundle(std::string_view bundle_bytes, AetherStatus* out_status) {
    return aether_host_resolver_register_bundle(
        handle_,
        reinterpret_cast<const uint8_t*>(bundle_bytes.data()),
        bundle_bytes.size(),
        out_status);
  }

  ScopedBuffer ResolveLayout(
      const std::string& route,
      const std::string& client_cached_lfh,
      const std::string& live_user_data_json,
      const std::vector<ActiveStudy>& studies,
      AetherStatus* out_status) const {
    std::vector<std::vector<AetherStudyFlag>> flag_storage;
    std::vector<AetherActiveStudy> c_studies;
    BuildCStudies(studies, &flag_storage, &c_studies);
    return ScopedBuffer(aether_host_resolver_resolve_layout(
        handle_,
        route.c_str(),
        client_cached_lfh.empty() ? nullptr : client_cached_lfh.c_str(),
        live_user_data_json.empty() ? "{}" : live_user_data_json.c_str(),
        c_studies.empty() ? nullptr : c_studies.data(),
        c_studies.size(),
        nullptr,
        nullptr,
        out_status));
  }

  ScopedBuffer TranscodeLayoutResponse(
      const std::string& route,
      std::string_view state_proto_bytes,
      const std::vector<ActiveStudy>& studies,
      AetherStatus* out_status) const {
    std::vector<std::vector<AetherStudyFlag>> flag_storage;
    std::vector<AetherActiveStudy> c_studies;
    BuildCStudies(studies, &flag_storage, &c_studies);
    return ScopedBuffer(aether_host_resolver_transcode_layout_response(
        handle_,
        route.c_str(),
        reinterpret_cast<const uint8_t*>(state_proto_bytes.data()),
        state_proto_bytes.size(),
        c_studies.empty() ? nullptr : c_studies.data(),
        c_studies.size(),
        out_status));
  }

 private:
  static void BuildCStudies(
      const std::vector<ActiveStudy>& studies,
      std::vector<std::vector<AetherStudyFlag>>* flag_storage,
      std::vector<AetherActiveStudy>* c_studies) {
    flag_storage->reserve(studies.size());
    c_studies->reserve(studies.size());
    for (const auto& s : studies) {
      std::vector<AetherStudyFlag> c_flags;
      c_flags.reserve(s.flags.size());
      for (const auto& [k, v] : s.flags) {
        c_flags.push_back(AetherStudyFlag{k.c_str(), v.c_str()});
      }
      flag_storage->push_back(std::move(c_flags));
      const auto& stored = flag_storage->back();
      c_studies->push_back(AetherActiveStudy{
          s.study_id.c_str(),
          s.arm.c_str(),
          stored.empty() ? nullptr : stored.data(),
          stored.size()});
    }
  }

  AetherHostResolver* handle_ = nullptr;
};

class ScopedHttpResponse {
 public:
  explicit ScopedHttpResponse(AetherHttpResponse* resp) : resp_(resp) {}
  ~ScopedHttpResponse() {
    if (resp_ != nullptr) {
      aether_server_response_free(resp_);
    }
  }

  ScopedHttpResponse(const ScopedHttpResponse&) = delete;
  ScopedHttpResponse& operator=(const ScopedHttpResponse&) = delete;

  ScopedHttpResponse(ScopedHttpResponse&& other) noexcept : resp_(other.resp_) {
    other.resp_ = nullptr;
  }

  ScopedHttpResponse& operator=(ScopedHttpResponse&& other) noexcept {
    if (this != &other) {
      if (resp_ != nullptr) {
        aether_server_response_free(resp_);
      }
      resp_ = other.resp_;
      other.resp_ = nullptr;
    }
    return *this;
  }

  const AetherHttpResponse* get() const { return resp_; }
  uint16_t status() const { return resp_ ? resp_->status : 500; }
  std::string_view body() const {
    if (resp_ == nullptr || resp_->body == nullptr) {
      return {};
    }
    return std::string_view(reinterpret_cast<const char*>(resp_->body),
                            resp_->body_len);
  }

 private:
  AetherHttpResponse* resp_ = nullptr;
};

inline ptrdiff_t PublishToChannel(const AetherServer* server,
                                  const std::string& channel,
                                  std::string_view payload) {
  return aether_server_publish(
      server, channel.c_str(),
      reinterpret_cast<const uint8_t*>(payload.data()), payload.size());
}

inline std::string RenderWebPatches(const AetherServer* server,
                                    const std::string& route,
                                    std::string_view tree_patches_bytes) {
  char* raw = aether_server_web_patches(
      server, route.c_str(),
      reinterpret_cast<const uint8_t*>(tree_patches_bytes.data()),
      tree_patches_bytes.size());
  if (raw == nullptr) {
    return {};
  }
  std::string out(raw);
  aether_server_free_string(raw);
  return out;
}
}  // namespace aether

#endif  /* AETHER_HPP_ */
