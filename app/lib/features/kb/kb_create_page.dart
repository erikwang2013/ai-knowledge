import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:go_router/go_router.dart';

import '../../core/api_client.dart';
import '../../core/session.dart';
import '../auth/auth_repository.dart';
import '../home/home_page.dart';
import '../org/org_switch.dart';
import 'kb_repository.dart';
import 'models.dart';

String? validateKbNameField(String? value) {
  final v = (value ?? '').trim();
  if (v.isEmpty) return '请输入知识库名称';
  if (v.runes.length > 64) return '知识库名称不能超过 64 个字符';
  return null;
}

class KbCreatePage extends ConsumerWidget {
  const KbCreatePage({super.key});

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final session = ref.watch(sessionProvider);
    final me = ref.watch(meProvider);
    return Scaffold(
      appBar: AppBar(title: const Text('新建知识库')),
      body: me.when(
        loading: () => const Center(child: CircularProgressIndicator()),
        error: (error, _) => Center(
          child: Column(
            mainAxisSize: MainAxisSize.min,
            children: [
              Text(error is ApiException ? authErrorMessage(error) : '加载失败，请稍后重试'),
              const SizedBox(height: 12),
              OutlinedButton(
                onPressed: () => ref.invalidate(meProvider),
                child: const Text('重试'),
              ),
            ],
          ),
        ),
        data: (data) => ListenableBuilder(
          listenable: session,
          builder: (context, _) {
            final selected = pickSelectedOrg(data, session.currentOrgId);
            if (selected == null) {
              return const Center(child: Text('未加入组织，无法创建知识库'));
            }
            return _KbCreateForm(key: ValueKey(selected.id), orgId: selected.id);
          },
        ),
      ),
    );
  }
}

class _KbCreateForm extends ConsumerStatefulWidget {
  const _KbCreateForm({super.key, required this.orgId});

  final String orgId;

  @override
  ConsumerState<_KbCreateForm> createState() => _KbCreateFormState();
}

class _KbCreateFormState extends ConsumerState<_KbCreateForm> {
  final _formKey = GlobalKey<FormState>();
  final _name = TextEditingController();
  final _desc = TextEditingController();
  List<ModelInfo>? _models;
  String? _modelId;
  String? _modelsError;
  String? _modelError;
  String? _submitError;
  bool _loadingModels = true;
  bool _submitting = false;

  @override
  void initState() {
    super.initState();
    _fetchModels();
  }

  @override
  void dispose() {
    _name.dispose();
    _desc.dispose();
    super.dispose();
  }

  Future<void> _fetchModels() async {
    try {
      final all = await ref.read(kbRepositoryProvider).fetchModels(widget.orgId);
      if (!mounted) return;
      final embs = all.where((m) => m.isEmbedding).toList();
      String? selected;
      if (embs.any((m) => m.id == _modelId)) {
        selected = _modelId;
      } else if (embs.isNotEmpty) {
        selected = embs.where((m) => m.isDefault).firstOrNull?.id ??
            (embs.length == 1 ? embs.first.id : null);
      }
      setState(() {
        _models = embs;
        _modelId = selected;
        _loadingModels = false;
        _modelsError = null;
      });
    } catch (e) {
      if (!mounted) return;
      setState(() {
        _loadingModels = false;
        _modelsError = kbErrorMessage(e);
      });
    }
  }

  void _retryModels() {
    setState(() {
      _loadingModels = true;
      _modelsError = null;
    });
    _fetchModels();
  }

  Future<void> _submit() async {
    if (_submitting) return;
    FocusScope.of(context).unfocus();
    final valid = _formKey.currentState!.validate();
    final modelError = _modelId == null ? '请选择嵌入模型' : null;
    if (!valid || modelError != null) {
      setState(() => _modelError = modelError);
      return;
    }
    setState(() {
      _submitting = true;
      _submitError = null;
      _modelError = null;
    });
    try {
      await ref.read(kbRepositoryProvider).createKb(
            orgId: widget.orgId,
            name: _name.text.trim(),
            description: _desc.text.trim(),
            embeddingModelId: _modelId!,
          );
      if (!mounted) return;
      if (context.canPop()) {
        context.pop(true);
      } else {
        context.go('/kbs');
      }
    } catch (e) {
      if (!mounted) return;
      setState(() {
        _submitting = false;
        _submitError = kbErrorMessage(e);
      });
    }
  }

  @override
  Widget build(BuildContext context) {
    final errorColor = Theme.of(context).colorScheme.error;
    return SingleChildScrollView(
      padding: const EdgeInsets.all(16),
      child: Form(
        key: _formKey,
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            TextFormField(
              key: const Key('kb_create_name'),
              controller: _name,
              enabled: !_submitting,
              decoration: const InputDecoration(
                labelText: '名称',
                hintText: '例如：产品知识库',
              ),
              validator: validateKbNameField,
            ),
            const SizedBox(height: 12),
            TextFormField(
              key: const Key('kb_create_desc'),
              controller: _desc,
              enabled: !_submitting,
              minLines: 2,
              maxLines: 4,
              decoration: const InputDecoration(labelText: '描述（可选）'),
            ),
            const SizedBox(height: 12),
            ..._buildModelField(errorColor),
            if (_submitError != null) ...[
              const SizedBox(height: 12),
              Text(
                _submitError!,
                key: const Key('kb_create_error'),
                style: TextStyle(color: errorColor),
              ),
            ],
            const SizedBox(height: 16),
            FilledButton(
              key: const Key('kb_create_submit'),
              onPressed: _submitting || _loadingModels ? null : _submit,
              child: Text(_submitting ? '创建中…' : '创建'),
            ),
          ],
        ),
      ),
    );
  }

  List<Widget> _buildModelField(Color errorColor) {
    if (_loadingModels) {
      return const [
        Padding(
          padding: EdgeInsets.symmetric(vertical: 12),
          child: Center(child: CircularProgressIndicator()),
        ),
      ];
    }
    if (_modelsError != null) {
      return [
        Text(_modelsError!, style: TextStyle(color: errorColor)),
        const SizedBox(height: 8),
        Align(
          alignment: Alignment.centerLeft,
          child: OutlinedButton(
            key: const Key('kb_create_models_retry'),
            onPressed: _retryModels,
            child: const Text('重试'),
          ),
        ),
      ];
    }
    final models = _models ?? const <ModelInfo>[];
    if (models.isEmpty) {
      return [
        const Text('暂无可用的嵌入模型'),
        if (_modelError != null)
          Padding(
            padding: const EdgeInsets.only(top: 4),
            child: Text(_modelError!, style: TextStyle(color: errorColor)),
          ),
      ];
    }
    return [
      DropdownButtonFormField<String>(
        key: const Key('kb_create_model'),
        initialValue: _modelId,
        decoration: InputDecoration(
          labelText: '嵌入模型',
          errorText: _modelError,
        ),
        items: [
          for (final m in models)
            DropdownMenuItem(value: m.id, child: Text(m.modelName)),
        ],
        onChanged: _submitting
            ? null
            : (v) => setState(() {
                  _modelId = v;
                  _modelError = null;
                }),
      ),
    ];
  }
}
