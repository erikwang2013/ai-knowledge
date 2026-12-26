import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../../core/aether_upload.dart';
import 'confirm_dialog.dart';
import 'file_picker_service.dart';
import 'kb_repository.dart';

enum DocSubmitMode { file, url, qa, note }

String? validateHttpUrlField(String? value) {
  final v = (value ?? '').trim();
  if (v.isEmpty) return '请输入 URL';
  final uri = Uri.tryParse(v);
  final scheme = uri?.scheme.toLowerCase();
  if (uri == null ||
      (scheme != 'http' && scheme != 'https') ||
      uri.host.isEmpty) {
    return '请输入合法的 http 或 https 链接';
  }
  return null;
}

String formatBytes(int bytes) {
  if (bytes < 1024) return '$bytes B';
  if (bytes < 1024 * 1024) return '${(bytes / 1024).toStringAsFixed(1)} KB';
  return '${(bytes / (1024 * 1024)).toStringAsFixed(1)} MB';
}

String _modeLabel(DocSubmitMode mode) => switch (mode) {
      DocSubmitMode.file => '文件',
      DocSubmitMode.url => 'URL',
      DocSubmitMode.qa => '问答',
      DocSubmitMode.note => '笔记',
    };

class DocSubmitSheet extends ConsumerStatefulWidget {
  const DocSubmitSheet({super.key, required this.kbId});

  final String kbId;

  @override
  ConsumerState<DocSubmitSheet> createState() => _DocSubmitSheetState();
}

class _DocSubmitSheetState extends ConsumerState<DocSubmitSheet> {
  final _formKey = GlobalKey<FormState>();
  final _url = TextEditingController();
  final _question = TextEditingController();
  final _answer = TextEditingController();
  final _noteTitle = TextEditingController();
  final _noteContent = TextEditingController();
  DocSubmitMode _mode = DocSubmitMode.file;
  PickedFile? _picked;
  String? _fileError;
  String? _submitError;
  bool _busy = false;
  bool _allowLeave = false;
  bool _left = false;
  int _sent = 0;
  int _total = 0;

  @override
  void dispose() {
    _url.dispose();
    _question.dispose();
    _answer.dispose();
    _noteTitle.dispose();
    _noteContent.dispose();
    super.dispose();
  }

  void _switchMode(DocSubmitMode mode) {
    if (_busy || _mode == mode) return;
    setState(() {
      _mode = mode;
      _submitError = null;
    });
  }

  Future<void> _pickFile() async {
    if (_busy) return;
    try {
      final picked = await ref.read(filePickerServiceProvider).pickFile();
      if (!mounted || picked == null) return;
      validateUploadFile(picked.name, picked.bytes);
      setState(() {
        _picked = picked;
        _fileError = null;
        _submitError = null;
      });
    } on UploadException catch (e) {
      if (!mounted) return;
      setState(() {
        _picked = null;
        _fileError = e.message;
      });
    } catch (_) {
      if (!mounted) return;
      setState(() {
        _picked = null;
        _fileError = '选择文件失败，请重试';
      });
    }
  }

  Future<void> _submit() async {
    if (_busy) return;
    FocusScope.of(context).unfocus();
    final repo = ref.read(kbRepositoryProvider);
    final kbId = widget.kbId;
    if (_mode == DocSubmitMode.file) {
      final picked = _picked;
      if (picked == null) {
        setState(() => _fileError = '请先选择文件');
        return;
      }
      try {
        validateUploadFile(picked.name, picked.bytes);
      } on UploadException catch (e) {
        setState(() {
          _fileError = e.message;
          _picked = null;
        });
        return;
      }
    } else if (!_formKey.currentState!.validate()) {
      return;
    }

    setState(() {
      _busy = true;
      _submitError = null;
      _sent = 0;
      _total = _mode == DocSubmitMode.file ? (_picked?.bytes.length ?? 0) : 0;
    });
    try {
      switch (_mode) {
        case DocSubmitMode.file:
          final picked = _picked!;
          await repo.submitFile(
            kbId,
            fileName: picked.name,
            bytes: picked.bytes,
            onProgress: (sent, total) {
              if (!mounted || _left) return;
              setState(() {
                _sent = sent;
                _total = total;
              });
            },
          );
        case DocSubmitMode.url:
          await repo.submitUrl(kbId, url: _url.text.trim());
        case DocSubmitMode.qa:
          await repo.submitQa(
            kbId,
            question: _question.text.trim(),
            answer: _answer.text.trim(),
          );
        case DocSubmitMode.note:
          await repo.submitNote(
            kbId,
            content: _noteContent.text.trim(),
            title: _noteTitle.text.trim(),
          );
      }
      if (!mounted || _left) return;
      _allowLeave = true;
      Navigator.of(context).pop(true);
    } catch (e) {
      if (!mounted || _left) return;
      setState(() {
        _busy = false;
        _submitError = kbErrorMessage(e);
      });
    }
  }

  Future<void> _confirmLeave() async {
    if (!_busy || _allowLeave) return;
    final leave = await showDestructiveConfirm(
      context,
      title: '正在上传/提交',
      content: '离开将中断当前操作，确定要离开吗？',
      confirmLabel: '离开',
      confirmKey: const Key('doc_leave_confirm'),
      cancelKey: const Key('doc_leave_cancel'),
    );
    if (!leave || !mounted) return;
    setState(() {
      _left = true;
      _allowLeave = true;
    });
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted) Navigator.of(context).pop(false);
    });
  }

  @override
  Widget build(BuildContext context) {
    final insets = MediaQuery.viewInsetsOf(context).bottom;
    return PopScope<bool>(
      canPop: !_busy || _allowLeave,
      onPopInvokedWithResult: (didPop, result) {
        if (didPop) return;
        _confirmLeave();
      },
      child: Padding(
        padding: EdgeInsets.only(bottom: insets),
        child: SafeArea(
          top: false,
          child: Padding(
            padding: const EdgeInsets.fromLTRB(16, 8, 16, 16),
            child: SingleChildScrollView(
              child: Column(
                mainAxisSize: MainAxisSize.min,
                crossAxisAlignment: CrossAxisAlignment.stretch,
                children: [
                  Row(
                    children: [
                      Expanded(
                        child: Text(
                          '提交知识',
                          style: Theme.of(context).textTheme.titleMedium,
                        ),
                      ),
                      IconButton(
                        key: const Key('doc_sheet_close'),
                        tooltip: '关闭',
                        onPressed: () => Navigator.of(context).maybePop(false),
                        icon: const Icon(Icons.close),
                      ),
                    ],
                  ),
                  const SizedBox(height: 4),
                  Wrap(
                    spacing: 8,
                    children: [
                      for (final mode in DocSubmitMode.values)
                        ChoiceChip(
                          key: Key('doc_mode_${mode.name}'),
                          label: Text(_modeLabel(mode)),
                          selected: _mode == mode,
                          onSelected: _busy ? null : (_) => _switchMode(mode),
                        ),
                    ],
                  ),
                  const SizedBox(height: 12),
                  Form(key: _formKey, child: _buildFields(context)),
                  if (_mode == DocSubmitMode.file && _busy) ...[
                    const SizedBox(height: 12),
                    LinearProgressIndicator(
                      key: const Key('doc_upload_progress'),
                      value: _total > 0
                          ? (_sent / _total).clamp(0.0, 1.0).toDouble()
                          : 0.0,
                    ),
                    const SizedBox(height: 4),
                    Text(
                      '上传中 $_sent / $_total 字节',
                      style: Theme.of(context).textTheme.bodySmall,
                    ),
                  ],
                  if (_submitError != null) ...[
                    const SizedBox(height: 8),
                    Text(
                      _submitError!,
                      key: const Key('doc_submit_error'),
                      style: TextStyle(
                        color: Theme.of(context).colorScheme.error,
                      ),
                    ),
                  ],
                  const SizedBox(height: 12),
                  FilledButton(
                    key: const Key('doc_submit_button'),
                    onPressed: _busy ? null : _submit,
                    child: Text(
                      _busy ? '提交中…' : (_submitError == null ? '提交' : '重试'),
                    ),
                  ),
                ],
              ),
            ),
          ),
        ),
      ),
    );
  }

  Widget _buildFields(BuildContext context) {
    switch (_mode) {
      case DocSubmitMode.file:
        return Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            OutlinedButton.icon(
              key: const Key('doc_pick_file'),
              onPressed: _busy ? null : _pickFile,
              icon: const Icon(Icons.attach_file),
              label: Text(_picked == null ? '选择文件' : '重新选择文件'),
            ),
            const SizedBox(height: 6),
            Text(
              '支持 pdf、docx、xlsx、pptx、md、markdown、txt、html、htm、csv，单个文件不超过 50 MB',
              style: Theme.of(context).textTheme.bodySmall,
            ),
            if (_picked != null) ...[
              const SizedBox(height: 8),
              Text(
                '${_picked!.name}（${formatBytes(_picked!.bytes.length)}）',
                key: const Key('doc_picked_file'),
              ),
            ],
            if (_fileError != null) ...[
              const SizedBox(height: 8),
              Text(
                _fileError!,
                key: const Key('doc_file_error'),
                style: TextStyle(color: Theme.of(context).colorScheme.error),
              ),
            ],
          ],
        );
      case DocSubmitMode.url:
        return TextFormField(
          key: const Key('doc_url_field'),
          controller: _url,
          enabled: !_busy,
          keyboardType: TextInputType.url,
          decoration: const InputDecoration(
            labelText: 'URL',
            hintText: 'https://example.com/docs',
          ),
          validator: validateHttpUrlField,
        );
      case DocSubmitMode.qa:
        return Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            TextFormField(
              key: const Key('doc_question_field'),
              controller: _question,
              enabled: !_busy,
              decoration: const InputDecoration(labelText: '问题'),
              validator: (v) =>
                  (v ?? '').trim().isEmpty ? '请输入问题' : null,
            ),
            const SizedBox(height: 12),
            TextFormField(
              key: const Key('doc_answer_field'),
              controller: _answer,
              enabled: !_busy,
              minLines: 2,
              maxLines: 5,
              decoration: const InputDecoration(labelText: '答案'),
              validator: (v) =>
                  (v ?? '').trim().isEmpty ? '请输入答案' : null,
            ),
          ],
        );
      case DocSubmitMode.note:
        return Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            TextFormField(
              key: const Key('doc_note_title_field'),
              controller: _noteTitle,
              enabled: !_busy,
              decoration: const InputDecoration(labelText: '标题（可选）'),
            ),
            const SizedBox(height: 12),
            TextFormField(
              key: const Key('doc_note_content_field'),
              controller: _noteContent,
              enabled: !_busy,
              minLines: 3,
              maxLines: 8,
              decoration: const InputDecoration(labelText: '内容'),
              validator: (v) =>
                  (v ?? '').trim().isEmpty ? '请输入笔记内容' : null,
            ),
          ],
        );
    }
  }
}
