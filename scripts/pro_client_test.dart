import 'dart:convert';
import 'dart:io';

import 'package:easytier_pro_app/src/auth/console_auth_service.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:shared_preferences/shared_preferences.dart';

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();
  HttpOverrides.global = null;
  test('MingHub device flow and EasyTier Pro workspace', () async {
    const origin = 'http://127.0.0.1:8080';
    SharedPreferences.setMockInitialValues({});
    final client = ConsoleAuthService(
      tokenStore: OAuthTokenStore(await SharedPreferences.getInstance()),
      consoleBaseUrl: origin,
    );
    final info = await client.startDeviceAuth();
    expect(Uri.parse(info.verificationUriComplete).queryParameters['device'], info.userCode);
    final login = await http.post(Uri.parse('$origin/api/login'),
        headers: {'Content-Type': 'application/json'},
        body: jsonEncode({'name': 'admin', 'password': Platform.environment['MINGHUB_ADMIN_PASSWORD']}));
    expect(login.statusCode, 200);
    final approval = await http.post(Uri.parse('$origin/api/v1/auth/device/confirm'),
        headers: {'Content-Type': 'application/json', 'Authorization': 'Bearer ${jsonDecode(login.body)['token']}'},
        body: jsonEncode({'code': info.userCode, 'approve': true}));
    expect(approval.statusCode, 200);
    final session = await client.completeDeviceAuth(info);
    final workspace = session.user.workspaces.single.id;
    final refreshed = await client.refreshSession(session, force: true);
    final token = refreshed.tokenSet.accessToken;
    expect(token != session.tokenSet.accessToken, isTrue);
    expect((await client.restoreSession())?.user.workspaces.single.id, workspace);
    final regions = await client.fetchRegions(accessToken: token);
    final network = await client.createNetwork(accessToken: token,
        workspaceId: workspace, name: 'Studio', regions: [regions.single.code]);
    expect((await client.fetchNetworks(accessToken: token, workspaceId: workspace)).single.id, network.id);
    final bootstrap = await client.prepareCoreBootstrap(accessToken: token, workspaceId: workspace);
    final again = await client.prepareCoreBootstrap(accessToken: token, workspaceId: workspace);
    expect(bootstrap.bootstrapToken == again.bootstrapToken, isTrue);
    expect(bootstrap.configServer, 'tcp://127.0.0.1:22020');
    final core = await Process.start(Platform.environment['TEST_CORE']!,
        ['--config-server', '${bootstrap.configServer}/${bootstrap.bootstrapToken}']);
    core.stdout.drain<void>();
    core.stderr.drain<void>();
    addTearDown(() => core.kill());
    var devices = await client.fetchManagedDevices(accessToken: token, workspaceId: workspace);
    for (var attempt = 0; devices.isEmpty && attempt < 20; attempt++) {
      await Future<void>.delayed(const Duration(seconds: 1));
      devices = await client.fetchManagedDevices(accessToken: token, workspaceId: workspace);
    }
    final joined = await client.attachDeviceToNetwork(accessToken: token,
        workspaceId: workspace, networkId: network.id, deviceId: devices.single.id);
    final nodes = await client.fetchNetworkDevices(accessToken: token,
        workspaceId: workspace, networkId: network.id);
    expect(nodes.single.id, joined.nodeId);
    await client.fetchNetworkSubnetRoutes(accessToken: token, workspaceId: workspace, networkId: network.id);
    await client.fetchNodeConfig(accessToken: token, workspaceId: workspace, nodeId: joined.nodeId);
    await client.removeNetworkNode(accessToken: token, workspaceId: workspace, nodeId: joined.nodeId);
    await client.deleteNetwork(accessToken: token, workspaceId: workspace, networkId: network.id);
    await client.logout();
    expect(await client.restoreSession(), isNull);
  }, timeout: const Timeout(Duration(minutes: 2)));
}
