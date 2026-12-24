# Current-build two-vCPU IA32_TSC_AUX isolation

The ignored KVM integration test passed on QEMU 11.1.4 / Linux 6.18.68-1-lts. CPU 0 and CPU 1 each received distinct IA32_TSC_AUX values in clones A and B. After writing A, B retained its original value; after writing B, A retained its own value. All four original per-vCPU values were restored. This proves isolation only for IA32_TSC_AUX in this configuration, not other MSRs.
