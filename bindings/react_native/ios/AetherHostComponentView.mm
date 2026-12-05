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

#import "AetherHostComponentView.h"

#import <react/renderer/components/AetherReactNativeSpec/ComponentDescriptors.h>
#import <react/renderer/components/AetherReactNativeSpec/EventEmitters.h>
#import <react/renderer/components/AetherReactNativeSpec/Props.h>
#import <react/renderer/components/AetherReactNativeSpec/RCTComponentViewHelpers.h>

#import "RCTFabricComponentsPlugins.h"

#if __has_include(<AetherReactNative/AetherReactNative-Swift.h>)
#import <AetherReactNative/AetherReactNative-Swift.h>
#else
#import "AetherReactNative-Swift.h"
#endif

using namespace facebook::react;

namespace {

NSString *ToNSString(const std::string &value) {
  return [NSString stringWithUTF8String:value.c_str()] ?: @"";
}

std::string ToStdString(NSString *value) {
  return std::string(value.UTF8String ?: "");
}

NSArray<NSString *> *ToNSArray(const std::vector<std::string> &values) {
  NSMutableArray<NSString *> *out = [NSMutableArray arrayWithCapacity:values.size()];
  for (const auto &value : values) {
    [out addObject:ToNSString(value)];
  }
  return out;
}

}  // namespace

@interface AetherHostComponentView () <RCTAetherHostViewProtocol>
@end

@implementation AetherHostComponentView {
  AetherHostBridge *_bridge;
}

+ (ComponentDescriptorProvider)componentDescriptorProvider {
  return concreteComponentDescriptorProvider<AetherHostComponentDescriptor>();
}

// Each view owns a surface, which can't move to another `<AetherHost>`.
+ (BOOL)shouldBeRecycled {
  return NO;
}

- (instancetype)initWithFrame:(CGRect)frame {
  if (self = [super initWithFrame:frame]) {
    static const auto defaultProps = std::make_shared<const AetherHostProps>();
    _props = defaultProps;

    _bridge = [AetherHostBridge new];
    __weak AetherHostComponentView *weakSelf = self;
    _bridge.onStateChange = ^(NSString *key, NSString *value) {
      [weakSelf emitStateChange:key value:value];
    };
    _bridge.onHostCall = ^(NSString *name, NSDictionary<NSString *, NSString *> *args) {
      [weakSelf emitHostCall:name args:args];
    };
    _bridge.onNavigate = ^(NSString *url, BOOL replace) {
      [weakSelf emitNavigate:url replace:replace];
    };
    _bridge.onLoadError = ^(NSString *message) {
      [weakSelf emitLoadError:message];
    };
    self.contentView = _bridge.view;
  }
  return self;
}

- (void)dealloc {
  [_bridge close];
}

- (void)didMoveToWindow {
  [super didMoveToWindow];
  if (self.window == nil) {
    return;
  }
  UIResponder *responder = self;
  while (responder != nil && ![responder isKindOfClass:[UIViewController class]]) {
    responder = responder.nextResponder;
  }
  [_bridge attachTo:(UIViewController *)responder];
}

- (void)updateProps:(const Props::Shared &)props oldProps:(const Props::Shared &)oldProps {
  const auto &oldViewProps = *std::static_pointer_cast<const AetherHostProps>(_props);
  const auto &newViewProps = *std::static_pointer_cast<const AetherHostProps>(props);

  // Everything a load depends on is set before the source, so the first load sees it.
  if (oldViewProps.trust != newViewProps.trust) {
    [_bridge setTrusted:newViewProps.trust == AetherHostTrust::Trusted];
  }
  if (oldViewProps.interceptNavigation != newViewProps.interceptNavigation) {
    [_bridge setInterceptNavigation:newViewProps.interceptNavigation];
  }
  if (oldViewProps.watchKeys != newViewProps.watchKeys) {
    [_bridge setWatchKeys:ToNSArray(newViewProps.watchKeys)];
  }
  if (oldViewProps.hostFunctions != newViewProps.hostFunctions) {
    [_bridge setHostFunctions:ToNSArray(newViewProps.hostFunctions)];
  }
  if (oldViewProps.stateJson != newViewProps.stateJson) {
    [_bridge setStateJSON:ToNSString(newViewProps.stateJson)];
  }
  if (oldViewProps.source != newViewProps.source) {
    [_bridge setSource:ToNSString(newViewProps.source)];
  }

  [super updateProps:props oldProps:oldProps];
}

- (std::shared_ptr<const AetherHostEventEmitter>)aetherEventEmitter {
  return std::static_pointer_cast<const AetherHostEventEmitter>(_eventEmitter);
}

- (void)emitStateChange:(NSString *)key value:(NSString *)value {
  if (auto emitter = [self aetherEventEmitter]) {
    emitter->onStateChange({.key = ToStdString(key), .value = ToStdString(value)});
  }
}

- (void)emitHostCall:(NSString *)name args:(NSDictionary<NSString *, NSString *> *)args {
  auto emitter = [self aetherEventEmitter];
  if (!emitter) {
    return;
  }
  NSData *json = [NSJSONSerialization dataWithJSONObject:args options:0 error:nil];
  NSString *text = json ? [[NSString alloc] initWithData:json encoding:NSUTF8StringEncoding] : @"{}";
  emitter->onHostCall({.name = ToStdString(name), .args = ToStdString(text)});
}

- (void)emitNavigate:(NSString *)url replace:(BOOL)replace {
  if (auto emitter = [self aetherEventEmitter]) {
    emitter->onNavigate({.url = ToStdString(url), .replace = static_cast<bool>(replace)});
  }
}

- (void)emitLoadError:(NSString *)message {
  if (auto emitter = [self aetherEventEmitter]) {
    emitter->onLoadError({.message = ToStdString(message)});
  }
}

@end

Class<RCTComponentViewProtocol> AetherHostCls(void) {
  return AetherHostComponentView.class;
}
