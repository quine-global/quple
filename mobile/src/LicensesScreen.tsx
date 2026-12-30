// The open source licenses page: what the app is built from (the list is made
// by scripts/licenses.mjs when its packages are installed).

import React, { useState } from 'react';
import { FlatList, Pressable, StyleSheet, Text, View } from 'react-native';

type Package = { name: string; version: string; license: string; url: string; texts: number[] };
type Licenses = { texts: string[]; packages: Package[] };

export function LicensesScreen(props: { c: { text: string; muted: string; accent: string; border: string }; onBack: () => void }) {
  const { c } = props;
  // Loaded when the page opens: it's half a megabyte.
  const [data] = useState<Licenses>(() => require('./licenses.json'));
  const [open, setOpen] = useState<number | null>(null);
  return (
    <View style={styles.page}>
      <View style={styles.header}>
        <Text style={[styles.title, { color: c.text }]}>Open source licenses</Text>
        <Pressable onPress={props.onBack} hitSlop={12}>
          <Text style={[styles.link, { color: c.accent }]}>Back</Text>
        </Pressable>
      </View>
      <FlatList
        data={data.packages}
        extraData={open}
        keyExtractor={(p, i) => `${i} ${p.name}`}
        ListHeaderComponent={
          <Text style={[styles.small, { color: c.muted }]}>
            Quple is built with this software. Calls run on Jitsi Meet (Apache License 2.0).
          </Text>
        }
        renderItem={({ item, index }) => (
          <View style={[styles.item, { borderColor: c.border }]}>
            <Pressable onPress={() => setOpen(open === index ? null : index)}>
              <Text style={[styles.name, { color: c.text }]}>
                {item.name} {item.version}
              </Text>
              <Text style={[styles.small, { color: c.muted }]}>{item.license}</Text>
            </Pressable>
            {open === index ? (
              <>
                <Text style={[styles.small, { color: c.muted }]} selectable>
                  {item.url}
                </Text>
                {item.texts.length === 0 ? (
                  <Text style={[styles.small, { color: c.muted }]}>It came without a copy of its license; see its site.</Text>
                ) : null}
                {item.texts.map(t => (
                  <Text key={t} style={[styles.text, { color: c.text }]} selectable>
                    {data.texts[t]}
                  </Text>
                ))}
              </>
            ) : null}
          </View>
        )}
      />
    </View>
  );
}

const styles = StyleSheet.create({
  page: { flex: 1, padding: 16 },
  header: { flexDirection: 'row', justifyContent: 'space-between', alignItems: 'center', marginBottom: 12 },
  title: { fontSize: 20, fontWeight: '600' },
  link: { fontSize: 16, fontWeight: '500' },
  item: { paddingVertical: 10, borderBottomWidth: 1 },
  name: { fontSize: 15 },
  small: { fontSize: 13 },
  text: { fontSize: 11, marginTop: 8 },
});
