import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:go_router/go_router.dart';

import '../../core/api_client.dart';
import 'auth_repository.dart';
import 'captcha_field.dart';
import 'login_page.dart';
import 'server_settings.dart';

class RegisterPage extends ConsumerStatefulWidget {
  const RegisterPage({super.key});

  @override
  ConsumerState<RegisterPage> createState() => _RegisterPageState();
}

class _RegisterPageState extends ConsumerState<RegisterPage> {
  final _formKey = GlobalKey<FormState>();
  final _username = TextEditingController();
  final _password = TextEditingController();
  final _confirm = TextEditingController();
  bool _obscurePassword = true;
  bool _obscureConfirm = true;
  bool _capsLock = false;
  bool _submitting = false;
  int _captchaResetToken = 0;
  CaptchaInput _captcha = const CaptchaInput.disabled();
  AuthFormError? _error;

  @override
  void dispose() {
    _username.dispose();
    _password.dispose();
    _confirm.dispose();
    super.dispose();
  }

  void _updateCapsLock() {
    final on = HardwareKeyboard.instance.lockModesEnabled
        .contains(KeyboardLockMode.capsLock);
    if (on != _capsLock) setState(() => _capsLock = on);
  }

  String? _validateConfirm(String? value) {
    final v = value ?? '';
    if (v.isEmpty) return '请再次输入密码';
    if (v != _password.text) return '两次输入的密码不一致';
    return null;
  }

  void _clearError(AuthErrorTarget target) {
    if (_error?.target == target) setState(() => _error = null);
  }

  void _onCaptchaChanged(CaptchaInput input) {
    setState(() => _captcha = input);
  }

  void _applyError(ApiException e) {
    final formError = authFormError(e);
    setState(() {
      _error = formError.target == AuthErrorTarget.captcha && !_captcha.enabled
          ? AuthFormError(AuthErrorTarget.general, formError.message)
          : formError;
      // 验证码一次性：任何注册失败都可能已消耗服务端的 key，换一张。
      if (_captcha.enabled || formError.target == AuthErrorTarget.captcha) {
        _captchaResetToken++;
      }
    });
  }

  Future<void> _submit() async {
    if (_submitting) return;
    FocusScope.of(context).unfocus();
    setState(() => _error = null);
    if (!_formKey.currentState!.validate()) return;
    if (_captcha.enabled && !_captcha.hasAnswer) {
      setState(
        () => _error = const AuthFormError(AuthErrorTarget.captcha, '请输入验证码'),
      );
      return;
    }
    setState(() => _submitting = true);
    try {
      await ref.read(authRepositoryProvider).register(
            username: _username.text.trim(),
            password: _password.text,
            captchaId: _captcha.captchaId,
            captcha: _captcha.captcha,
          );
      if (!mounted) return;
      context.go('/');
    } on ApiException catch (e) {
      if (!mounted) return;
      _applyError(e);
    } catch (_) {
      if (!mounted) return;
      setState(() {
        _error = const AuthFormError(
          AuthErrorTarget.general,
          '网络错误，请检查网络后重试',
        );
        if (_captcha.enabled) _captchaResetToken++;
      });
    } finally {
      if (mounted) setState(() => _submitting = false);
    }
  }

  String? _fieldError(AuthErrorTarget target) =>
      _error?.target == target ? _error!.message : null;

  @override
  Widget build(BuildContext context) {
    final capsHint = _capsLock && (_obscurePassword || _obscureConfirm);
    return Scaffold(
      body: SafeArea(
        child: Center(
          child: SingleChildScrollView(
            padding: const EdgeInsets.all(24),
            child: ConstrainedBox(
              constraints: const BoxConstraints(maxWidth: 420),
              child: Form(
                key: _formKey,
                autovalidateMode: AutovalidateMode.onUserInteractionIfError,
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.stretch,
                  children: [
                    Text(
                      '注册',
                      style: Theme.of(context).textTheme.headlineMedium,
                      textAlign: TextAlign.center,
                    ),
                    const SizedBox(height: 24),
                    TextFormField(
                      key: const Key('register_username'),
                      controller: _username,
                      textInputAction: TextInputAction.next,
                      autocorrect: false,
                      decoration: InputDecoration(
                        labelText: '用户名',
                        helperText: '3-64 位字母、数字或下划线',
                        errorText: _fieldError(AuthErrorTarget.username),
                      ),
                      validator: validateUsernameField,
                      onChanged: (_) => _clearError(AuthErrorTarget.username),
                    ),
                    const SizedBox(height: 12),
                    TextFormField(
                      key: const Key('register_password'),
                      controller: _password,
                      obscureText: _obscurePassword,
                      textInputAction: TextInputAction.next,
                      autocorrect: false,
                      enableSuggestions: false,
                      decoration: InputDecoration(
                        labelText: '密码',
                        helperText: '至少 8 个字符',
                        errorText: _fieldError(AuthErrorTarget.password),
                        suffixIcon: IconButton(
                          tooltip: _obscurePassword ? '显示密码' : '隐藏密码',
                          icon: Icon(
                            _obscurePassword
                                ? Icons.visibility_off
                                : Icons.visibility,
                          ),
                          onPressed: () => setState(
                            () => _obscurePassword = !_obscurePassword,
                          ),
                        ),
                      ),
                      validator: validatePasswordField,
                      onChanged: (_) {
                        _updateCapsLock();
                        _clearError(AuthErrorTarget.password);
                      },
                    ),
                    const SizedBox(height: 12),
                    TextFormField(
                      key: const Key('register_confirm'),
                      controller: _confirm,
                      obscureText: _obscureConfirm,
                      textInputAction: TextInputAction.done,
                      autocorrect: false,
                      enableSuggestions: false,
                      decoration: InputDecoration(
                        labelText: '确认密码',
                        suffixIcon: IconButton(
                          tooltip: _obscureConfirm ? '显示密码' : '隐藏密码',
                          icon: Icon(
                            _obscureConfirm
                                ? Icons.visibility_off
                                : Icons.visibility,
                          ),
                          onPressed: () => setState(
                            () => _obscureConfirm = !_obscureConfirm,
                          ),
                        ),
                      ),
                      validator: _validateConfirm,
                      onChanged: (_) => _updateCapsLock(),
                      onFieldSubmitted: (_) => _submit(),
                    ),
                    if (capsHint) ...[
                      const SizedBox(height: 6),
                      Text(
                        '大写锁定已开启',
                        style: TextStyle(
                          color: Theme.of(context).colorScheme.error,
                        ),
                      ),
                    ],
                    const SizedBox(height: 12),
                    CaptchaField(
                      repository: ref.read(authRepositoryProvider),
                      onUserEdit: () => _clearError(AuthErrorTarget.captcha),
                      errorText: _fieldError(AuthErrorTarget.captcha),
                      resetToken: _captchaResetToken,
                      onChanged: _onCaptchaChanged,
                    ),
                    if (_error?.target == AuthErrorTarget.general) ...[
                      const SizedBox(height: 12),
                      Text(
                        _error!.message,
                        style: TextStyle(
                          color: Theme.of(context).colorScheme.error,
                        ),
                      ),
                    ],
                    const SizedBox(height: 20),
                    FilledButton(
                      key: const Key('register_submit'),
                      onPressed: _submitting ? null : _submit,
                      child: _submitting
                          ? const SizedBox(
                              height: 18,
                              width: 18,
                              child: CircularProgressIndicator(strokeWidth: 2),
                            )
                          : const Text('注册'),
                    ),
                    const SizedBox(height: 8),
                    TextButton(
                      key: const Key('go_login'),
                      onPressed: _submitting ? null : () => context.go('/login'),
                      child: const Text('已有账号？去登录'),
                    ),
                    const SizedBox(height: 4),
                    Align(
                      alignment: Alignment.center,
                      child: ServerSettingsButton(
                        onSaved: () {
                          if (!mounted) return;
                          setState(() {
                            _error = null;
                            _captcha = const CaptchaInput.disabled();
                            _captchaResetToken++;
                          });
                        },
                      ),
                    ),
                  ],
                ),
              ),
            ),
          ),
        ),
      ),
    );
  }
}
