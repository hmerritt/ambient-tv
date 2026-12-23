import { useKeepAwake } from "expo-keep-awake";

import AmbientScene from "@/components/AmbientScene";
import AppShellStyles from "@/components/AppShellStyles";
import { recordEvent } from "@/utils/analytics";

recordEvent("pageview");

export default function App() {
    // Keep screen awake
    useKeepAwake();

    return (
        <>
            <AppShellStyles />
            <AmbientScene />
        </>
    );
}
