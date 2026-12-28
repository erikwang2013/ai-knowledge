import 'package:flutter/material.dart';

import '../auth/auth_repository.dart';

OrgInfo? pickSelectedOrg(MeData me, String? currentOrgId) =>
    me.orgs.where((o) => o.id == currentOrgId).firstOrNull ??
    me.orgs.where((o) => o.id == me.defaultOrgId).firstOrNull ??
    me.orgs.firstOrNull;

String orgRoleLabel(String role) {
  switch (role) {
    case 'owner':
      return '所有者';
    case 'admin':
      return '管理员';
    case 'member':
      return '成员';
    default:
      return role;
  }
}

class OrgSwitch extends StatelessWidget {
  const OrgSwitch({
    super.key,
    required this.orgs,
    required this.selectedId,
    required this.onSelected,
  });

  final List<OrgInfo> orgs;
  final String? selectedId;
  final ValueChanged<String> onSelected;

  @override
  Widget build(BuildContext context) {
    return Column(
      children: [
        for (final org in orgs)
          ListTile(
            key: Key('org_${org.id}'),
            contentPadding: EdgeInsets.zero,
            leading: Icon(
              org.id == selectedId
                  ? Icons.radio_button_checked
                  : Icons.radio_button_unchecked,
            ),
            title: Text(org.name),
            subtitle: Text(org.kind == 0 ? '个人空间' : '企业组织'),
            trailing: Text(orgRoleLabel(org.role)),
            onTap: () => onSelected(org.id),
          ),
      ],
    );
  }
}
