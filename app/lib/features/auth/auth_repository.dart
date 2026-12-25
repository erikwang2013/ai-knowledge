import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../../core/api_client.dart';
import '../../core/session.dart';

class CaptchaInfo {
  const CaptchaInfo({
    required this.enabled,
    this.captchaId,
    this.image,
    this.type,
    this.extra,
  });

  const CaptchaInfo.disabled()
      : enabled = false,
        captchaId = null,
        image = null,
        type = null,
        extra = null;

  factory CaptchaInfo.fromJson(Map<String, dynamic> json) => CaptchaInfo(
        enabled: json['enabled'] == true,
        captchaId: json['captcha_id']?.toString(),
        image: json['image'] as String?,
        type: json['type']?.toString(),
        extra: json['extra'],
      );

  final bool enabled;
  final String? captchaId;
  final String? image;
  final String? type;
  final Object? extra;
}

class AppUser {
  const AppUser({
    required this.id,
    required this.username,
    required this.nickname,
  });

  factory AppUser.fromJson(Map<String, dynamic> json) => AppUser(
        id: '${json['id']}',
        username: json['username']?.toString() ?? '',
        nickname: json['nickname']?.toString() ?? '',
      );

  final String id;
  final String username;
  final String nickname;
}

class OrgInfo {
  const OrgInfo({
    required this.id,
    required this.name,
    required this.kind,
    required this.role,
  });

  factory OrgInfo.fromJson(Map<String, dynamic> json) => OrgInfo(
        id: '${json['id']}',
        name: json['name']?.toString() ?? '',
        kind: json['kind'] is num ? (json['kind'] as num).toInt() : 0,
        role: json['role']?.toString() ?? '',
      );

  final String id;
  final String name;
  final int kind;
  final String role;
}

class MeData {
  const MeData({
    required this.user,
    required this.orgs,
    this.defaultOrgId,
  });

  factory MeData.fromJson(Map<String, dynamic> json) => MeData(
        user: AppUser.fromJson(Map<String, dynamic>.from(json['user'] as Map)),
        orgs: [
          for (final org in (json['orgs'] as List? ?? const []))
            OrgInfo.fromJson(Map<String, dynamic>.from(org as Map)),
        ],
        defaultOrgId: json['default_org_id']?.toString(),
      );

  final AppUser user;
  final List<OrgInfo> orgs;
  final String? defaultOrgId;
}

enum AuthErrorTarget { username, password, captcha, general }

class AuthFormError {
  const AuthFormError(this.target, this.message);

  final AuthErrorTarget target;
  final String message;
}

String authErrorMessage(ApiException e) {
  switch (e.err) {
    case 'auth.invalid_credentials':
      return '用户名或密码错误';
    case 'auth.username_taken':
      return '用户名已存在';
    case 'auth.captcha_invalid':
      return '验证码错误，请重试';
    case 'auth.throttled':
      return '操作过于频繁，请稍后再试';
    case 'auth.invalid_username':
      return '用户名需为 3-64 位字母、数字或下划线';
    case 'auth.invalid_password':
      return '密码长度需为 8-1024 个字符';
    case 'auth.forbidden':
      return '账号已被禁用';
    case 'auth.unauthorized':
      return '登录已过期，请重新登录';
    default:
      return e.msg.isNotEmpty ? e.msg : '请求失败 (${e.code})';
  }
}

AuthFormError authFormError(ApiException e) {
  final message = authErrorMessage(e);
  switch (e.err) {
    case 'auth.invalid_username':
    case 'auth.username_taken':
      return AuthFormError(AuthErrorTarget.username, message);
    case 'auth.invalid_credentials':
    case 'auth.invalid_password':
      return AuthFormError(AuthErrorTarget.password, message);
    case 'auth.captcha_invalid':
      return AuthFormError(AuthErrorTarget.captcha, message);
    default:
      return AuthFormError(AuthErrorTarget.general, message);
  }
}

abstract class AuthRepository {
  Future<CaptchaInfo> fetchCaptcha();

  Future<void> login({
    required String username,
    required String password,
    required String captchaId,
    required Object? captcha,
  });

  Future<void> register({
    required String username,
    required String password,
    required String captchaId,
    required Object? captcha,
  });

  Future<MeData> fetchMe();

  Future<void> logout();
}

class HttpAuthRepository implements AuthRepository {
  HttpAuthRepository(this._api, this._session);

  final ApiClient _api;
  final Session _session;

  @override
  Future<CaptchaInfo> fetchCaptcha() async {
    final data = await _api.get('/api/v1/app/captcha/new');
    if (data is Map) {
      return CaptchaInfo.fromJson(Map<String, dynamic>.from(data));
    }
    return const CaptchaInfo.disabled();
  }

  @override
  Future<void> login({
    required String username,
    required String password,
    required String captchaId,
    required Object? captcha,
  }) async {
    final data = await _api.post(
      '/api/v1/app/auth/login',
      data: _authBody(username, password, captchaId, captcha),
    );
    await _storeToken(data);
  }

  @override
  Future<void> register({
    required String username,
    required String password,
    required String captchaId,
    required Object? captcha,
  }) async {
    final data = await _api.post(
      '/api/v1/app/auth/register',
      data: _authBody(username, password, captchaId, captcha),
    );
    await _storeToken(data);
  }

  Map<String, Object?> _authBody(
    String username,
    String password,
    String captchaId,
    Object? captcha,
  ) =>
      {
        'username': username,
        'password': password,
        'captcha_id': captchaId,
        'captcha': captcha,
      };

  Future<void> _storeToken(Object? data) async {
    final token = data is Map ? data['token'] : null;
    if (token is! String || token.isEmpty) {
      throw const ApiException(500, null, '响应缺少登录令牌');
    }
    await _session.setToken(token);
  }

  @override
  Future<MeData> fetchMe() async {
    final data = await _api.get('/api/v1/app/me');
    if (data is! Map) {
      throw const ApiException(500, null, '响应格式异常');
    }
    return MeData.fromJson(Map<String, dynamic>.from(data));
  }

  @override
  Future<void> logout() async {
    await _api.post('/api/v1/app/auth/logout');
  }
}

final authRepositoryProvider = Provider<AuthRepository>(
  (ref) => HttpAuthRepository(
    ref.watch(apiClientProvider),
    ref.watch(sessionProvider),
  ),
);
