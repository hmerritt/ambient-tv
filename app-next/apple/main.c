// Xcode links the Rust static library into the platform application target.
extern void ambient_main(void);

int main(void) {
    ambient_main();
    return 0;
}
