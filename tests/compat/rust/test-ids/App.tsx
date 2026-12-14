import { mount, signal, Text, View } from "nsh";
import { Named } from "app/native";

const name = signal("first");

mount(() => (
  <View class="flex-1 items-center justify-center gap-4">
    <Named name={name()} />
    <View testID="clear" class="px-4 py-2" onPress={() => name.set("")}>
      <Text>Clear</Text>
    </View>
    <View testID="restore" class="px-4 py-2" onPress={() => name.set("again")}>
      <Text>Again</Text>
    </View>
    <View testID="rename" class="px-4 py-2" onPress={() => name.set("renamed")}>
      <Text>Rename</Text>
    </View>
  </View>
));
