#import <NetworkExtension/NetworkExtension.h>

static NSString *const providerID = @"app.minghub.ming.tunnel";

// Called on a Rust blocking worker, never on the main thread.
char *ming_host(const char *request) {
    @autoreleasepool {
        NSData *data = [NSData dataWithBytes:request length:strlen(request)];
        NSDictionary *args = [NSJSONSerialization JSONObjectWithData:data options:0 error:nil];
        dispatch_semaphore_t ready = dispatch_semaphore_create(0);
        __block NSString *response = nil;
        void (^finish)(NSString *) = ^(NSString *value) {
            response = value;
            dispatch_semaphore_signal(ready);
        };
        NSString *offline = @"{\"state\":\"offline\"}";
        NSString *connecting = @"{\"state\":\"connecting\"}";
        [NETunnelProviderManager loadAllFromPreferencesWithCompletionHandler:^(NSArray *items, NSError *error) {
            if (error) { finish(nil); return; }
            NETunnelProviderManager *manager = nil;
            for (NETunnelProviderManager *item in items) {
                NETunnelProviderProtocol *proto = (NETunnelProviderProtocol *)item.protocolConfiguration;
                if ([proto.providerBundleIdentifier isEqual:providerID]) { manager = item; break; }
            }
            NETunnelProviderSession *session = (NETunnelProviderSession *)manager.connection;
            if (args[@"stop"]) {
                [session stopVPNTunnel];
                finish(offline);
                return;
            }
            if (!args[@"input"]) {
                switch (session.status) {
                    case NEVPNStatusConnected:
                        if (![session sendProviderMessage:[@"status" dataUsingEncoding:NSUTF8StringEncoding]
                            returnError:nil responseHandler:^(NSData *reply) {
                                finish(reply ? [[NSString alloc] initWithData:reply encoding:NSUTF8StringEncoding] : nil);
                            }]) finish(nil);
                        break;
                    case NEVPNStatusConnecting:
                    case NEVPNStatusReasserting: finish(connecting); break;
                    default: finish(offline);
                }
                return;
            }
            if (session.status != NEVPNStatusDisconnected && session.status != NEVPNStatusInvalid) {
                finish(nil); return;
            }
            if (!manager) manager = [NETunnelProviderManager new];
            NETunnelProviderProtocol *proto = [NETunnelProviderProtocol new];
            proto.providerBundleIdentifier = providerID;
            proto.serverAddress = @"ming";
            manager.protocolConfiguration = proto;
            manager.localizedDescription = @"ming";
            manager.enabled = YES;
            [manager saveToPreferencesWithCompletionHandler:^(NSError *saveError) {
                if (saveError) { finish(nil); return; }
                [manager loadFromPreferencesWithCompletionHandler:^(NSError *loadError) {
                    NETunnelProviderSession *vpn = (NETunnelProviderSession *)manager.connection;
                    finish(!loadError && [vpn startTunnelWithOptions:@{@"setup": data} andReturnError:nil] ? connecting : nil);
                }];
            }];
        }];
        // Consent can take arbitrarily long. Never start a connection after a timed-out request.
        dispatch_time_t timeout = args[@"input"] ? DISPATCH_TIME_FOREVER : dispatch_time(DISPATCH_TIME_NOW, 8*NSEC_PER_SEC);
        if (dispatch_semaphore_wait(ready, timeout)) return NULL;
        return response ? strdup(response.UTF8String) : NULL;
    }
}
void ming_host_free(char *response) { free(response); }
