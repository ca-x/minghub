#import <NetworkExtension/NetworkExtension.h>
#import <arpa/inet.h>
#import <fcntl.h>
#import <unistd.h>

extern char *ming_tunnel(const char *json, int fd);
extern void ming_tunnel_free(char *result);

static id command(NSDictionary *message, int fd) {
    NSData *data = [NSJSONSerialization dataWithJSONObject:message options:0 error:nil];
    NSString *json = [[NSString alloc] initWithData:data encoding:NSUTF8StringEncoding];
    if (!json) return nil;
    char *reply = ming_tunnel(json.UTF8String, fd);
    if (!reply) return nil;
    NSData *result = [NSData dataWithBytes:reply length:strlen(reply)];
    ming_tunnel_free(reply);
    return [NSJSONSerialization JSONObjectWithData:result options:NSJSONReadingFragmentsAllowed error:nil];
}

static NSError *failure(void) {
    return [NSError errorWithDomain:@"app.minghub.ming.tunnel" code:1 userInfo:nil];
}

static NEIPv4Route *route(NSString *cidr) {
    NSArray *parts = [cidr componentsSeparatedByString:@"/"];
    struct in_addr ip, mask;
    if (parts.count > 2 || inet_pton(AF_INET, [parts.firstObject UTF8String], &ip) != 1) return nil;
    int bits = parts.count == 2 ? [parts.lastObject intValue] : 32;
    if (bits < 0 || bits > 32 || (parts.count == 2 && ![parts.lastObject isEqual:@(bits).stringValue])) return nil;
    mask.s_addr = bits ? htonl(UINT32_MAX << (32 - bits)) : 0;
    ip.s_addr &= mask.s_addr;
    char base[INET_ADDRSTRLEN], netmask[INET_ADDRSTRLEN];
    return [[NEIPv4Route alloc] initWithDestinationAddress:@(inet_ntop(AF_INET,&ip,base,sizeof base))
        subnetMask:@(inet_ntop(AF_INET,&mask,netmask,sizeof netmask))];
}

@interface MingProvider : NEPacketTunnelProvider
@end
@implementation MingProvider {
    dispatch_queue_t _queue;
    dispatch_source_t _timer, _reader;
    int _flow, _tun;
    NSDictionary *_status;
    NSDictionary *_config;
    BOOL _changing;
}
- (instancetype)init {
    if ((self = [super init])) {
        _queue = dispatch_queue_create("ming.tunnel", DISPATCH_QUEUE_SERIAL);
        _flow = _tun = -1;
    }
    return self;
}

// Match EasyTier's iOS packet framing without accessing private utun APIs.
- (void)readFlow {
    [self.packetFlow readPacketsWithCompletionHandler:^(NSArray<NSData *> *packets, NSArray<NSNumber *> *families) {
        dispatch_async(self->_queue, ^{
            if (!self->_timer) return;
            if (self->_reader) {
                [packets enumerateObjectsUsingBlock:^(NSData *packet, NSUInteger i, BOOL *stop) {
                    uint32_t family = htonl(families[i].unsignedIntValue);
                    NSMutableData *frame = [NSMutableData dataWithBytes:&family length:4];
                    [frame appendData:packet];
                    send(self->_flow, frame.bytes, frame.length, MSG_DONTWAIT);
                }];
            }
            [self readFlow];
        });
    }];
}

- (void)closeBridge {
    if (_reader) {
        dispatch_source_cancel(_reader);
        _reader = nil;
    }
    if (_tun >= 0) close(_tun);
    _flow = _tun = -1;
    _config = nil;
}

- (BOOL)attach {
    int pair[2];
    if (socketpair(AF_UNIX,SOCK_DGRAM,0,pair)) return NO;
    int flow = pair[0], tun = pair[1];
    if (!command(@{},tun)) { close(flow); close(tun); return NO; }
    [self closeBridge];
    _flow = flow;
    _tun = tun;

    _reader = dispatch_source_create(DISPATCH_SOURCE_TYPE_READ,flow,0,_queue);
    dispatch_source_set_cancel_handler(_reader, ^{ close(flow); });
    dispatch_source_set_event_handler(_reader, ^{
        uint8_t packet[65540];
        for (int i=0; i<64; i++) {
            ssize_t n = recv(flow,packet,sizeof packet,MSG_DONTWAIT);
            if (n<=4) break;
            uint32_t family;
            memcpy(&family,packet,4);
            [self.packetFlow writePackets:@[[NSData dataWithBytes:packet+4 length:n-4]] withProtocols:@[@(ntohl(family))]];
        }
    });
    dispatch_resume(_reader);
    return YES;
}

- (void)refresh {
    if (_changing) return;
    _status = command(@{},-1);
    if (!_status) { [self cancelTunnelWithError:failure()]; return; }
    NSDictionary *config = _status[@"tun"];
    if (![config[@"addresses"] count]) {
        if (_config) {
            command(@{},0);
            [self closeBridge];
            [self setTunnelNetworkSettings:nil completionHandler:nil];
        }
        return;
    }
    if ([_config isEqual:config]) return;
    NSMutableArray *v4 = [NSMutableArray array], *v6 = [NSMutableArray array];
    NSMutableArray *masks = [NSMutableArray array], *prefixes = [NSMutableArray array];
    NSMutableArray *routes4 = [NSMutableArray array], *routes6 = [NSMutableArray array];
    for (NSString *cidr in config[@"addresses"]) {
        NSArray *parts = [cidr componentsSeparatedByString:@"/"];
        if ([cidr containsString:@":"]) {
            [v6 addObject:parts.firstObject];
            [prefixes addObject:@([parts.lastObject intValue])];
        } else {
            NEIPv4Route *local = route(cidr);
            if (!local) { [self cancelTunnelWithError:failure()]; return; }
            [v4 addObject:parts.firstObject];
            [masks addObject:local.destinationSubnetMask];
        }
    }
    for (NSString *cidr in config[@"routes"]) {
        if ([cidr containsString:@":"]) {
            NSArray *parts = [cidr componentsSeparatedByString:@"/"];
            [routes6 addObject:[[NEIPv6Route alloc] initWithDestinationAddress:parts.firstObject networkPrefixLength:@([parts.lastObject intValue])]];
        } else if (route(cidr)) [routes4 addObject:route(cidr)];
    }
    NEPacketTunnelNetworkSettings *settings = [[NEPacketTunnelNetworkSettings alloc] initWithTunnelRemoteAddress:@"127.0.0.1"];
    if (v4.count) {
        settings.IPv4Settings = [[NEIPv4Settings alloc] initWithAddresses:v4 subnetMasks:masks];
        settings.IPv4Settings.includedRoutes = routes4;
    }
    if (v6.count) {
        settings.IPv6Settings = [[NEIPv6Settings alloc] initWithAddresses:v6 networkPrefixLengths:prefixes];
        settings.IPv6Settings.includedRoutes = routes6;
    }
    if ([config[@"dns"] isKindOfClass:NSString.class]) {
        settings.DNSSettings = [[NEDNSSettings alloc] initWithServers:@[config[@"dns"]]];
    }
    settings.MTU = @1380;
    _changing = YES;
    __weak MingProvider *weakSelf = self;
    [self setTunnelNetworkSettings:settings completionHandler:^(NSError *error) {
        MingProvider *self = weakSelf;
        if (!self) return;
        dispatch_async(self->_queue, ^{
            self->_changing = NO;
            if (!self->_timer) return;
            if (error || ![self attach]) {
                [self cancelTunnelWithError:error ?: failure()];
            } else self->_config = config;
        });
    }];
}

- (void)startTunnelWithOptions:(NSDictionary *)options completionHandler:(void (^)(NSError *))completion {
    dispatch_async(_queue, ^{
        NSData *data = options[@"setup"];
        NSDictionary *args = data ? [NSJSONSerialization JSONObjectWithData:data options:0 error:nil] : nil;
        if (!args[@"input"] || !(self->_status = command(args,-1))) { completion(failure()); return; }
        self->_timer = dispatch_source_create(DISPATCH_SOURCE_TYPE_TIMER,0,0,self->_queue);
        dispatch_source_set_timer(self->_timer,DISPATCH_TIME_NOW,NSEC_PER_SEC,NSEC_PER_SEC/10);
        dispatch_source_set_event_handler(self->_timer,^{ [self refresh]; });
        dispatch_resume(self->_timer);
        [self readFlow];
        // Enrollment can wait for approval. No system routes until an IP is assigned.
        completion(nil);
    });
}
- (void)handleAppMessage:(NSData *)message completionHandler:(void (^)(NSData *))completion {
    dispatch_async(_queue, ^{
        if (completion) completion([NSJSONSerialization dataWithJSONObject:self->_status ?: @{} options:0 error:nil]);
    });
}
- (void)stopTunnelWithReason:(NEProviderStopReason)reason completionHandler:(void (^)(void))completion {
    dispatch_async(_queue, ^{
        if (self->_timer) dispatch_source_cancel(self->_timer);
        self->_timer = nil;
        command(@{@"stop":@YES},-1);
        [self closeBridge];
        self->_status = nil;
        completion();
    });
}
@end
