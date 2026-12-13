#!/bin/bash
#SBATCH --job-name=hello
#SBATCH --cpus-per-task=2
#SBATCH --mem=4G
#SBATCH --time=00:10:00

echo "hello from $SLURM_JOB_ID"
