import 'dart:async';

import 'package:ai_knowledge/core/api_client.dart';
import 'package:ai_knowledge/core/server_config.dart';
import 'package:ai_knowledge/core/session.dart';
import 'package:ai_knowledge/features/auth/auth_repository.dart';
import 'package:ai_knowledge/main.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';

import 'captcha_test_helpers.dart';

class _MemoryServerUrlStore implements ServerUrlStore {
  String? value;

  @override
  Future<String?> read() async => value;

  @override
  Future<void> write(String url) async {
    value = url;
  }
}

class _MemoryTokenStore implements TokenStore {
  String? value;

  @override
  Future<String?> read() async => value;

  @override
  Future<void> write(String token) async {
    value = token;
  }

  @override
  Future<void> delete() async {
    value = null;
  }
}

class _FakeAuthRepository implements AuthRepository {
  _FakeAuthRepository(this.session);

  final Session session;
  CaptchaInfo captchaInfo = const CaptchaInfo.disabled();
  Object? captchaError;
  int fetchCaptchaCalls = 0;
  int loginCalls = 0;
  int registerCalls = 0;
  int logoutCalls = 0;
  Completer<void>? pendingLogin;
  ApiException? loginError;
  ApiException? registerError;
  ApiException? logoutError;
  bool logoutClearsSessionOnError = false;
  String? lastUsername;
  String? lastPassword;
  String? lastCaptchaId;
  Object? lastCaptcha;

  MeData meData = const MeData(
    user: AppUser(id: '1', username: 'alice', nickname: 'alice'),
    orgs: [
      OrgInfo(id: '1', name: 'alice 的个人空间', kind: 0, role: 'owner'),
      OrgInfo(id: '2', name: '团队A', kind: 1, role: 'member'),
    ],
    defaultOrgId: '1',
  );

  @override
  Future<CaptchaInfo> fetchCaptcha() async {
    fetchCaptchaCalls++;
    if (captchaError != null) throw captchaError!;
    return captchaInfo;
  }

  @override
  Future<void> login({
    required String username,
    required String password,
    required String captchaId,
    required Object? captcha,
  }) async {
    loginCalls++;
    lastUsername = username;
    lastPassword = password;
    lastCaptchaId = captchaId;
    lastCaptcha = captcha;
    if (loginError != null) throw loginError!;
    final pending = pendingLogin;
    if (pending != null) await pending.future;
    await session.setToken('token-$loginCalls');
  }

  @override
  Future<void> register({
    required String username,
    required String password,
    required String captchaId,
    required Object? captcha,
  }) async {
    registerCalls++;
    lastUsername = username;
    lastPassword = password;
    lastCaptchaId = captchaId;
    lastCaptcha = captcha;
    if (registerError != null) throw registerError!;
    await session.setToken('token-register');
  }

  @override
  Future<MeData> fetchMe() async => meData;

  @override
  Future<void> logout() async {
    logoutCalls++;
    if (logoutError != null) {
      if (logoutClearsSessionOnError) await session.clear();
      throw logoutError!;
    }
  }
}

Future<({
  _FakeAuthRepository repo,
  Session session,
  ServerConfig serverConfig,
  _MemoryServerUrlStore serverStore,
})> _pumpApp(
  WidgetTester tester, {
  void Function(_FakeAuthRepository repo)? setup,
}) async {
  final session = Session(store: _MemoryTokenStore());
  final repo = _FakeAuthRepository(session);
  setup?.call(repo);
  final serverStore = _MemoryServerUrlStore();
  final serverConfig = ServerConfig(
    defaultUrl: 'http://127.0.0.1:8080',
    store: serverStore,
  );
  await tester.pumpWidget(
    ProviderScope(
      overrides: [
        sessionProvider.overrideWithValue(session),
        authRepositoryProvider.overrideWithValue(repo),
        serverConfigProvider.overrideWithValue(serverConfig),
      ],
      child: const AiKnowledgeApp(),
    ),
  );
  await tester.pumpAndSettle();
  return (
    repo: repo,
    session: session,
    serverConfig: serverConfig,
    serverStore: serverStore,
  );
}

Future<void> _login(WidgetTester tester, String username, String password) async {
  await tester.enterText(find.byKey(const Key('login_username')), username);
  await tester.enterText(find.byKey(const Key('login_password')), password);
  await tester.tap(find.byKey(const Key('login_submit')));
}

void main() {
  testWidgets('unauthenticated user lands on login and empty username fails validation',
      (tester) async {
    final app = await _pumpApp(tester);

    expect(find.text('登录'), findsWidgets);
    expect(app.repo.fetchCaptchaCalls, 1);
    expect(find.byKey(const Key('captcha_answer')), findsNothing);

    await tester.tap(find.byKey(const Key('login_submit')));
    await tester.pumpAndSettle();

    expect(find.text('请输入用户名'), findsOneWidget);
    expect(find.text('请输入密码'), findsOneWidget);
    expect(app.repo.loginCalls, 0);
  });

  testWidgets('login success trims username, sends empty captcha and navigates home',
      (tester) async {
    final app = await _pumpApp(tester);

    await _login(tester, '  alice  ', 'password1');
    await tester.pumpAndSettle();

    expect(app.repo.loginCalls, 1);
    expect(app.repo.lastUsername, 'alice');
    expect(app.repo.lastCaptchaId, '');
    expect(app.repo.lastCaptcha, '');
    expect(app.session.isAuthenticated, isTrue);
    expect(find.text('进入知识库'), findsOneWidget);
    expect(find.text('当前组织：alice 的个人空间'), findsOneWidget);
  });

  testWidgets('login error code is mapped to inline password error', (tester) async {
    final app = await _pumpApp(tester, setup: (repo) {
      repo.loginError = const ApiException(
        400,
        'auth.invalid_credentials',
        '用户名或密码错误',
      );
    });

    await _login(tester, 'alice', 'wrong-password');
    await tester.pumpAndSettle();

    expect(find.text('用户名或密码错误'), findsOneWidget);
    expect(find.byKey(const Key('login_submit')), findsOneWidget);
    expect(app.repo.loginCalls, 1);
    expect(
      tester.widget<FilledButton>(find.byKey(const Key('login_submit'))).onPressed,
      isNotNull,
    );
  });

  testWidgets('rapid repeated login taps only send one request', (tester) async {
    final app = await _pumpApp(tester, setup: (repo) {
      repo.pendingLogin = Completer<void>();
    });

    await tester.enterText(find.byKey(const Key('login_username')), 'alice');
    await tester.enterText(find.byKey(const Key('login_password')), 'password1');
    await tester.tap(find.byKey(const Key('login_submit')));
    await tester.tap(find.byKey(const Key('login_submit')));
    await tester.tap(find.byKey(const Key('login_submit')));
    await tester.pump();

    expect(app.repo.loginCalls, 1);
    expect(
      tester.widget<FilledButton>(find.byKey(const Key('login_submit'))).onPressed,
      isNull,
    );

    app.repo.pendingLogin!.complete();
    await tester.pumpAndSettle();

    expect(app.repo.loginCalls, 1);
    expect(find.text('进入知识库'), findsOneWidget);
  });

  testWidgets('register page blocks submit when passwords mismatch', (tester) async {
    final app = await _pumpApp(tester);

    await tester.tap(find.byKey(const Key('go_register')));
    await tester.pumpAndSettle();
    expect(find.byKey(const Key('register_submit')), findsOneWidget);

    await tester.enterText(find.byKey(const Key('register_username')), '  bob_1  ');
    await tester.enterText(find.byKey(const Key('register_password')), 'password1');
    await tester.enterText(find.byKey(const Key('register_confirm')), 'password2');
    await tester.tap(find.byKey(const Key('register_submit')));
    await tester.pumpAndSettle();

    expect(find.text('两次输入的密码不一致'), findsOneWidget);
    expect(app.repo.registerCalls, 0);

    await tester.enterText(find.byKey(const Key('register_confirm')), 'password1');
    await tester.tap(find.byKey(const Key('register_submit')));
    await tester.pumpAndSettle();

    expect(app.repo.registerCalls, 1);
    expect(app.repo.lastUsername, 'bob_1');
    expect(app.session.isAuthenticated, isTrue);
    expect(find.text('进入知识库'), findsOneWidget);
  });

  testWidgets('register username taken is shown inline', (tester) async {
    final app = await _pumpApp(tester, setup: (repo) {
      repo.registerError = const ApiException(
        409,
        'auth.username_taken',
        '用户名已存在',
      );
    });

    await tester.tap(find.byKey(const Key('go_register')));
    await tester.pumpAndSettle();
    await tester.enterText(find.byKey(const Key('register_username')), 'alice');
    await tester.enterText(find.byKey(const Key('register_password')), 'password1');
    await tester.enterText(find.byKey(const Key('register_confirm')), 'password1');
    await tester.tap(find.byKey(const Key('register_submit')));
    await tester.pumpAndSettle();

    expect(find.text('用户名已存在'), findsOneWidget);
    expect(app.repo.registerCalls, 1);
    expect(find.byKey(const Key('register_submit')), findsOneWidget);
  });

  testWidgets('home switches org and logout returns to login', (tester) async {
    final app = await _pumpApp(tester);

    await _login(tester, 'alice', 'password1');
    await tester.pumpAndSettle();

    await tester.tap(find.byKey(const Key('org_2')));
    await tester.pump();

    expect(app.session.currentOrgId, '2');
    expect(find.text('当前组织：团队A'), findsOneWidget);

    await tester.tap(find.byKey(const Key('home_logout')));
    await tester.pumpAndSettle();

    expect(app.repo.logoutCalls, 1);
    expect(app.session.isAuthenticated, isFalse);
    expect(find.byKey(const Key('login_submit')), findsOneWidget);
  });

  testWidgets('logout 401 returns to login even if session clears mid-request',
      (tester) async {
    final app = await _pumpApp(tester, setup: (repo) {
      repo.logoutError = const ApiException(401, 'auth.unauthorized', '未登录');
      repo.logoutClearsSessionOnError = true;
    });

    await _login(tester, 'alice', 'password1');
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const Key('home_logout')));
    await tester.pumpAndSettle();

    expect(app.repo.logoutCalls, 1);
    expect(app.session.isAuthenticated, isFalse);
    expect(find.byKey(const Key('login_submit')), findsOneWidget);
    expect(tester.takeException(), isNull);
  });

  testWidgets('logout network failure still clears local session', (tester) async {
    final app = await _pumpApp(tester, setup: (repo) {
      repo.logoutError = const ApiException(0, null, '网络错误，请检查网络后重试');
    });

    await _login(tester, 'alice', 'password1');
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const Key('home_logout')));
    await tester.pumpAndSettle();

    expect(app.repo.logoutCalls, 1);
    expect(app.session.isAuthenticated, isFalse);
    expect(find.byKey(const Key('login_submit')), findsOneWidget);
  });

  testWidgets('server settings validates, persists URL and reloads captcha',
      (tester) async {
    final app = await _pumpApp(tester);
    expect(app.repo.fetchCaptchaCalls, 1);

    await tester.tap(find.byKey(const Key('server_settings_button')));
    await tester.pumpAndSettle();
    expect(find.byKey(const Key('server_url_field')), findsOneWidget);
    expect(
      tester.widget<TextField>(find.byKey(const Key('server_url_field')))
          .controller
          ?.text,
      'http://127.0.0.1:8080',
    );

    await tester.enterText(
      find.byKey(const Key('server_url_field')),
      'ftp://bad',
    );
    await tester.tap(find.byKey(const Key('server_url_save')));
    await tester.pump();
    expect(find.text('服务器地址需以 http:// 或 https:// 开头'), findsOneWidget);
    expect(app.serverConfig.baseUrl, 'http://127.0.0.1:8080');
    expect(app.serverStore.value, isNull);

    await tester.enterText(
      find.byKey(const Key('server_url_field')),
      'https://kb.example.com/',
    );
    await tester.tap(find.byKey(const Key('server_url_save')));
    await tester.pumpAndSettle();

    expect(find.byKey(const Key('server_url_field')), findsNothing);
    expect(app.serverConfig.baseUrl, 'https://kb.example.com');
    expect(app.serverStore.value, 'https://kb.example.com');
    expect(app.repo.fetchCaptchaCalls, 2);
  });

  testWidgets('register page exposes server settings', (tester) async {
    await _pumpApp(tester);
    await tester.tap(find.byKey(const Key('go_register')));
    await tester.pumpAndSettle();
    expect(find.byKey(const Key('server_settings_button')), findsOneWidget);
  });

  testWidgets('enabled click captcha gates login and sends Click payload',
      (tester) async {
    tester.view.physicalSize = const Size(800, 1400);
    tester.view.devicePixelRatio = 1.0;
    addTearDown(tester.view.resetPhysicalSize);
    addTearDown(tester.view.resetDevicePixelRatio);

    final app = await _pumpApp(tester, setup: (repo) {
      repo.captchaInfo = CaptchaInfo(
        enabled: true,
        captchaId: 'cap-1',
        type: 'click',
        image: captchaPngDataUri(300, 200),
        extra: {
          'texts': [
            {'text': '云', 'order': 1},
            {'text': '风', 'order': 2},
          ],
        },
      );
    });
    expect(find.byKey(const Key('captcha_answer')), findsOneWidget);

    await _login(tester, 'alice', 'password1');
    await tester.pumpAndSettle();
    expect(find.text('请输入验证码'), findsOneWidget);
    expect(app.repo.loginCalls, 0);

    final box = find.byKey(const Key('captcha_click_image'));
    await tester.tapAt(tester.getTopLeft(box) + const Offset(60, 80));
    await tester.pump();
    // 首次点击会清除验证码错误文案并改变布局，重新取图块原点。
    await tester.tapAt(tester.getTopLeft(box) + const Offset(180, 120));
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const Key('login_submit')));
    await tester.pumpAndSettle();

    expect(app.repo.loginCalls, 1);
    expect(app.repo.lastCaptchaId, 'cap-1');
    expect(app.repo.lastCaptcha, {
      'Click': [
        [60.0, 80.0],
        [180.0, 120.0],
      ],
    });
    expect(find.text('进入知识库'), findsOneWidget);
  });

  testWidgets('enabled click captcha gates registration and sends Click payload',
      (tester) async {
    tester.view.physicalSize = const Size(800, 1400);
    tester.view.devicePixelRatio = 1.0;
    addTearDown(tester.view.resetPhysicalSize);
    addTearDown(tester.view.resetDevicePixelRatio);

    final app = await _pumpApp(tester, setup: (repo) {
      repo.captchaInfo = CaptchaInfo(
        enabled: true,
        captchaId: 'cap-reg',
        type: 'click',
        image: captchaPngDataUri(300, 200),
        extra: {
          'texts': [
            {'text': '山', 'order': 1},
          ],
        },
      );
    });

    await tester.tap(find.byKey(const Key('go_register')));
    await tester.pumpAndSettle();
    expect(find.byKey(const Key('captcha_click_image')), findsOneWidget);

    await tester.enterText(find.byKey(const Key('register_username')), 'bob_1');
    await tester.enterText(find.byKey(const Key('register_password')), 'password1');
    await tester.enterText(find.byKey(const Key('register_confirm')), 'password1');
    await tester.tap(find.byKey(const Key('register_submit')));
    await tester.pumpAndSettle();
    expect(find.text('请输入验证码'), findsOneWidget);
    expect(app.repo.registerCalls, 0);

    final box = find.byKey(const Key('captcha_click_image'));
    await tester.tapAt(tester.getTopLeft(box) + const Offset(72, 96));
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const Key('register_submit')));
    await tester.pumpAndSettle();

    expect(app.repo.registerCalls, 1);
    expect(app.repo.lastCaptchaId, 'cap-reg');
    expect(app.repo.lastCaptcha, {
      'Click': [
        [72.0, 96.0],
      ],
    });
    expect(find.text('进入知识库'), findsOneWidget);
  });
}
